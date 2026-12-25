//! One engine database in a directory of its own, removed when the database closes.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use fundamental_typeql::TypeqlResult;
use tracing::{debug, warn};
use typedb_database::{Database, transaction::TransactionRead};
use typedb_diagnostics::diagnostics_manager::DiagnosticsManager;
use typedb_options::{MvccCleanupStrategy, TransactionOptions, byte_size::ByteSize};
use typedb_storage::{durability_client::WALClient, keyspace::rocks_resources::RocksResources};

use super::Report;

/// The limit of the block cache, and of the write buffers, every database of the process
/// shares, in megabytes. Neither is allocated ahead, and a smaller limit opens no faster.
const ROCKS_MEGABYTES: u64 = 64;

/// Where Linux mounts memory as a file system: a database there never touches a disk.
const MEMORY_DIRECTORY: &str = "/dev/shm";

/// A database and the directory it lives in.
///
/// The database is declared first, so that it closes, and its background threads stop, before
/// the directory goes.
pub(crate) struct Store {
    database: Arc<Database<WALClient>>,
    _directory: Directory,
}

impl Store {
    /// Opens a new, empty database: in `/dev/shm` where there is one, else in the system's
    /// temporary directory.
    pub(crate) fn open() -> TypeqlResult<Self> {
        let name = unique_name();
        let memory = Path::new(MEMORY_DIRECTORY);
        if memory.is_dir() {
            let path = memory.join(&name);
            match open_at(&path) {
                Ok(database) => return Ok(Self::new(database, path)),
                Err(error) => {
                    warn!(path = %path.display(), code = error.server_code(), "no database could be opened in memory, falling back to the temporary directory");
                }
            }
        }
        let path = env::temp_dir().join(&name);
        open_at(&path).map(|database| Self::new(database, path))
    }

    fn new(database: Database<WALClient>, path: PathBuf) -> Self {
        debug!(path = %path.display(), "database opened");
        Self {
            database: Arc::new(database),
            _directory: Directory(path),
        }
    }

    /// The database, for a transaction to open on.
    pub(crate) fn database(&self) -> Arc<Database<WALClient>> {
        self.database.clone()
    }

    /// The schema as last committed, as one `define` query: every type, then every function.
    /// Read as a server reads it, in a read transaction of its own.
    pub(crate) fn schema(&self) -> TypeqlResult<String> {
        let transaction = TransactionRead::open(self.database(), TransactionOptions::default())
            .map_err(|error| Report::of(&error, &[]).error())?;
        transaction
            .schema()
            .map_err(|error| Report::of(&error, &[]).error())
    }
}

/// A database's directory, removed when dropped.
struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            warn!(path = %self.0.display(), %error, "could not remove the database directory");
        }
    }
}

/// What every database of the process shares.
struct Shared {
    /// The engine's diagnostics, switched off. Making one samples the system, which takes most
    /// of a tenth of a second: it is made once, not once per database.
    diagnostics: DiagnosticsManager,
    /// RocksDB's block cache and write buffers.
    rocks: RocksResources,
}

fn open_at(path: &Path) -> TypeqlResult<Database<WALClient>> {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    let shared = SHARED.get_or_init(|| {
        debug!(
            megabytes = ROCKS_MEGABYTES,
            "first database of the process: starting the engine"
        );
        Shared {
            diagnostics: DiagnosticsManager::new_disabled(),
            rocks: RocksResources::new(
                ByteSize::mb(ROCKS_MEGABYTES),
                ByteSize::mb(ROCKS_MEGABYTES),
            ),
        }
    });
    Database::open(
        path,
        &shared.diagnostics,
        &shared.rocks,
        MvccCleanupStrategy::Disabled,
    )
    .map_err(|error| Report::of(&error, &[]).error())
}

/// A directory name no other database has: of this process, of any other, or left by one.
fn unique_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!(
        "fundamental-typeql-memory-{}-{nanos}-{}",
        process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_names_of_one_process_differ() {
        assert_ne!(unique_name(), unique_name());
    }

    #[test]
    fn a_closed_database_leaves_no_directory() {
        let store = Store::open().unwrap();
        let path = store._directory.0.clone();
        assert!(path.is_dir());
        drop(store);
        assert!(!path.exists());
    }
}
