//! One engine database in a directory of its own, removed when the database closes.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, Once, OnceLock,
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

/// What the name of every database's directory starts with.
const PREFIX: &str = "fundamental-typeql-memory-";

/// Where Linux lists the processes that exist, each as a directory named by its id.
const PROCESSES: &str = "/proc";

/// The process id namespace of this process, as Linux names it.
const OWN_NAMESPACE: &str = "/proc/self/ns/pid";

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
    /// temporary directory. The first of a process first removes the directories that
    /// processes which no longer exist left in both.
    pub(crate) fn open() -> TypeqlResult<Self> {
        let namespace = own_namespace();
        sweep_once(namespace);
        let name = unique_name(namespace.unwrap_or(0));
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

/// A directory name no other database has: of this process, of any other, or left by one. It
/// says whose the directory is: the process id `namespace` (`0` where there is none to read),
/// then the process id.
fn unique_name(namespace: u64) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!(
        "{PREFIX}{namespace}-{}-{nanos}-{}",
        process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// The process id namespace and the process id in the `name` of a database's directory.
/// `None` for any other name, and for one written before names said their namespace.
fn owner_of(name: &str) -> Option<(u64, u32)> {
    let mut parts = name.strip_prefix(PREFIX)?.split('-');
    let namespace = parts.next()?.parse().ok()?;
    let process = parts.next()?.parse().ok()?;
    let nanos = parts.next()?.parse::<u128>();
    let counter = parts.next()?.parse::<u64>();
    (nanos.is_ok() && counter.is_ok() && parts.next().is_none()).then_some((namespace, process))
}

/// The process id namespace this process runs in: `None` where the system does not say, as
/// anywhere but on Linux.
///
/// Two containers that share `/dev/shm` each count their processes from one, so a process id
/// says whose a directory is only together with its namespace.
fn own_namespace() -> Option<u64> {
    let link = fs::read_link(OWN_NAMESPACE).ok()?;
    namespace_in(link.to_str()?)
}

/// The number in `pid:[4026531836]`, which is what the namespace's link reads.
fn namespace_in(link: &str) -> Option<u64> {
    link.strip_prefix("pid:[")?.strip_suffix(']')?.parse().ok()
}

/// Whether a process with the id `process` exists, in this process's namespace.
fn process_exists(process: u32) -> bool {
    Path::new(PROCESSES).join(process.to_string()).exists()
}

/// Once in the life of the process, removes what dead processes of `namespace` left where
/// databases are opened. Without a namespace nothing tells a dead process from a live one,
/// and nothing is removed.
fn sweep_once(namespace: Option<u64>) {
    static SWEPT: Once = Once::new();
    SWEPT.call_once(|| match namespace {
        Some(namespace) => sweep_where_databases_open(namespace),
        None => debug!("the system lists no processes: stale database directories are left"),
    });
}

/// Sweeps `/dev/shm` and the temporary directory of what dead processes of `namespace` left.
fn sweep_where_databases_open(namespace: u64) {
    for root in [PathBuf::from(MEMORY_DIRECTORY), env::temp_dir()] {
        let removed = sweep(&root, namespace, process_exists);
        debug!(root = %root.display(), removed, "stale database directories swept");
    }
}

/// Removes the database directories in `root` whose process, one of `namespace`, no longer
/// `exists`, and answers how many went.
///
/// A directory of a process that exists is never touched, whoever sweeps: a process id taken
/// again by another process only keeps a stale directory until that one ends. Two processes
/// may sweep at once, so a directory that is already gone, or that cannot be removed, is
/// passed over.
fn sweep(root: &Path, namespace: u64, exists: impl Fn(u32) -> bool) -> usize {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let owner = entry.file_name().to_str().and_then(owner_of);
            owner.is_some_and(|(of, process)| of == namespace && !exists(process))
        })
        .filter(|entry| removed(&entry.path()))
        .count()
}

/// Removes the stale directory at `path`, and answers whether it went.
fn removed(path: &Path) -> bool {
    let gone = fs::remove_dir_all(path);
    if let Err(error) = &gone {
        debug!(path = %path.display(), %error, "stale database directory not removed");
    }
    gone.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A namespace no test process runs in, and one beside it.
    const NAMESPACE: u64 = 7;
    const OTHER_NAMESPACE: u64 = 8;

    /// A process that exists, and one that does not.
    const LIVE: u32 = 11;
    const DEAD: u32 = 12;

    /// An empty directory of the test's own, removed when the test ends.
    fn root() -> Directory {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "fundamental-typeql-sweep-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Directory(path)
    }

    /// A directory called `name` in `root`, holding a file as a database's does.
    fn left(root: &Directory, name: &str) -> PathBuf {
        let path = root.0.join(name);
        fs::create_dir_all(path.join("wal")).unwrap();
        fs::write(path.join("wal").join("0"), b"written").unwrap();
        path
    }

    fn sweep_of(root: &Directory) -> usize {
        sweep(&root.0, NAMESPACE, |process| process == LIVE)
    }

    #[test]
    fn two_names_of_one_process_differ() {
        assert_ne!(unique_name(NAMESPACE), unique_name(NAMESPACE));
    }

    #[test]
    fn a_name_says_which_process_of_which_namespace_it_belongs_to() {
        let name = unique_name(NAMESPACE);

        assert_eq!(owner_of(&name), Some((NAMESPACE, process::id())));
        assert_eq!(
            owner_of(&format!("{PREFIX}7-12-1700000000-3")),
            Some((7, 12))
        );
    }

    #[test]
    fn a_name_of_another_shape_belongs_to_no_process() {
        // As names were before they said their namespace: the process id came first.
        assert_eq!(owner_of(&format!("{PREFIX}12-1700000000-3")), None);
        assert_eq!(owner_of(&format!("{PREFIX}7-12-1700000000-3-9")), None);
        assert_eq!(owner_of(&format!("{PREFIX}7-twelve-1700000000-3")), None);
        assert_eq!(owner_of(&format!("{PREFIX}7-12-1700000000-")), None);
        assert_eq!(owner_of("fundamental-typeql-7-12-1700000000-3"), None);
        assert_eq!(owner_of(""), None);
    }

    #[test]
    fn the_namespace_is_the_number_its_link_reads() {
        assert_eq!(namespace_in("pid:[4026531836]"), Some(4_026_531_836));
        assert_eq!(namespace_in("net:[4026531836]"), None);
        assert_eq!(namespace_in("pid:[4026531836"), None);
        assert_eq!(namespace_in("pid:[]"), None);
    }

    #[test]
    fn a_sweep_removes_what_a_dead_process_left() {
        let root = root();
        let stale = left(&root, &format!("{PREFIX}{NAMESPACE}-{DEAD}-1700000000-0"));
        let second = left(&root, &format!("{PREFIX}{NAMESPACE}-{DEAD}-1700000000-1"));

        assert_eq!(sweep_of(&root), 2);

        assert!(!stale.exists() && !second.exists());
        // Swept again, as by a second process, there is nothing left to remove.
        assert_eq!(sweep_of(&root), 0);
    }

    #[test]
    fn a_sweep_leaves_the_directory_of_a_process_that_exists() {
        let root = root();
        let live = left(&root, &format!("{PREFIX}{NAMESPACE}-{LIVE}-1700000000-0"));

        assert_eq!(sweep_of(&root), 0);

        assert!(live.join("wal").join("0").is_file());
    }

    #[test]
    fn a_sweep_leaves_what_another_namespace_or_no_database_owns() {
        let root = root();
        let kept = [
            left(
                &root,
                &format!("{PREFIX}{OTHER_NAMESPACE}-{DEAD}-1700000000-0"),
            ),
            left(&root, &format!("{PREFIX}{DEAD}-1700000000-0")),
            left(&root, &format!("{PREFIX}notes")),
            left(&root, "someone-elses"),
        ];
        let file = root
            .0
            .join(format!("{PREFIX}{NAMESPACE}-{LIVE}-1700000000-9"));
        fs::write(&file, b"not a directory").unwrap();

        assert_eq!(sweep_of(&root), 0);

        assert!(kept.iter().all(|path| path.is_dir()) && file.is_file());
    }

    #[test]
    fn a_sweep_of_a_directory_that_is_not_there_removes_nothing() {
        let root = root();

        assert_eq!(sweep(&root.0.join("absent"), NAMESPACE, |_| false), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_linux_this_process_exists_and_has_a_namespace() {
        assert!(own_namespace().is_some());
        assert!(process_exists(process::id()));
    }

    #[test]
    fn an_open_database_survives_the_sweep_of_its_own_process() {
        let store = Store::open().unwrap();
        let path = store._directory.0.clone();
        let parent = path.parent().unwrap();

        let namespace = own_namespace().unwrap_or(0);
        sweep(parent, namespace, process_exists);

        assert!(path.is_dir());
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
