use std::{fmt, sync::Arc};

use tracing::instrument;

use super::{MemoryError, MemoryTransaction, TransactionKind, store::Store};

/// One empty TypeDB database, run by the engine inside this process.
///
/// A clone is the same database. Its directory, in memory where the system has `/dev/shm`, is
/// removed when the last clone, and the last transaction begun on it, is dropped.
///
/// Two of them share nothing, so every test takes its own:
///
/// ```rust
/// use fundamental_core::model::typeql::Value;
/// use fundamental_typeql_memory::{Answer, MemoryTypedb, TransactionKind};
///
/// # fn main() -> Result<(), fundamental_typeql_memory::MemoryError> {
/// let database = MemoryTypedb::new()?;
///
/// let mut schema = database.begin(TransactionKind::Schema)?;
/// schema.query("define attribute name value string; entity person, owns name @key;", &[])?;
/// schema.commit()?;
///
/// let mut write = database.begin(TransactionKind::Write)?;
/// let name = Value::String("Ada".to_owned());
/// write.query("given $name: string; insert $p isa person, has name == $name;", &[("name", name)])?;
/// write.commit()?;
///
/// let mut read = database.begin(TransactionKind::Read)?;
/// let Answer::Rows(rows) = read.query("match $p isa person, has name $n;", &[])? else {
///     unreachable!("a match answers rows");
/// };
/// assert_eq!(rows[0].value("n"), Some(&Value::String("Ada".to_owned())));
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct MemoryTypedb {
    store: Arc<Store>,
}

impl MemoryTypedb {
    /// Opens a new, empty database in a directory of its own.
    ///
    /// The first one of a process takes about a tenth of a second, each later one about a
    /// hundredth.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Engine`] when the engine cannot create the database: no writable
    /// directory, or no room in it.
    #[instrument(level = "debug")]
    pub fn new() -> Result<Self, MemoryError> {
        Store::open().map(|store| Self {
            store: Arc::new(store),
        })
    }

    /// Begins a transaction of `kind`, reading the database as it is now.
    ///
    /// A schema transaction waits for the write transactions that are open, and a write
    /// transaction for an open schema transaction, as on a server: begin one in a thread that
    /// holds the other and it fails once the engine's wait runs out.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Engine`] when the engine cannot open the transaction.
    #[instrument(level = "debug", skip(self))]
    pub fn begin(&self, kind: TransactionKind) -> Result<MemoryTransaction, MemoryError> {
        MemoryTransaction::open(self.store.clone(), kind)
    }
}

/// A database is shared between threads, as the asynchronous seam above it needs.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MemoryTypedb>();
};

impl fmt::Debug for MemoryTypedb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTypedb").finish_non_exhaustive()
    }
}
