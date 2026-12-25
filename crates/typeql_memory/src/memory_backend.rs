//! [`MemoryBackend`]: the [`Backend`] over TypeDB's engine in this process.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use fundamental_typeql::{
    Answer, Backend, BackendTransaction, BeginOptions, Query, TransactionKind, TypeqlError,
    TypeqlResult,
};
use tokio::task::{AbortHandle, spawn_blocking};
use tokio::time::sleep;
use tracing::{debug, error, instrument};

use crate::engine::{EngineTransaction, Store};

/// How long a transaction may stay open when it is begun with no timeout of its own: a
/// server's default.
const TRANSACTION_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How long opening a transaction waits for the schema lock when it is begun with no wait of
/// its own: a server's default.
const SCHEMA_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// What a driver says of a transaction asked of a connection that was closed.
const CONNECTION_CLOSED: &str =
    "[CXN05] Connection Error: The connection has been closed and no further operation is allowed.";

/// What follows the panic of TypeDB issue 8128, told from its message alone: a panic that
/// crosses the blocking pool keeps its message and loses where it was raised.
const JOIN_IN_A_BRANCH: &str = "This is the panic of https://github.com/typedb/typedb/issues/8128, \
     in TypeDB 3.15.0 to 3.16.0-rc2: a `try` block or a branch of an `or` that joins, such as \
     `try { $r links (owner: $o); $o has name $n; }`, is planned with a row too short for what \
     it is handed. A TypeDB server exits on it, with every connection. Match the join outside \
     the block and leave one statement in each branch, or ask two queries";

/// One connection to a [`MemoryTypedb`](crate::MemoryTypedb): the seam's [`Backend`], answered
/// by TypeDB's own engine inside this process.
///
/// It behaves as [`DriverBackend`](fundamental_typeql::DriverBackend) does on a server of the
/// same version: the same rows, documents and schema text, the same error for the same
/// refusal, and a transaction ended by the same failures. The engine blocks while it works, so
/// every operation runs on Tokio's blocking pool and never on the thread that awaits it.
///
/// Both limits of [`BeginOptions`] are honoured. A transaction left open past its
/// [`timeout`](BeginOptions::timeout) is ended, and the operations after that are refused; a
/// transaction that needs the schema lock waits for it no longer than
/// [`schema_lock_timeout`](BeginOptions::schema_lock_timeout). Left `None`, they are a
/// server's defaults: five minutes and ten seconds.
///
/// ```
/// use fundamental_typeql::{Backend, BeginOptions, Query, TransactionKind};
/// use fundamental_typeql_memory::MemoryTypedb;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), fundamental_typeql::TypeqlError> {
/// let backend = MemoryTypedb::new()?.backend();
///
/// let mut schema = backend.begin(TransactionKind::Schema, &BeginOptions::new()).await?;
/// schema.query(&Query::new("define entity person;")).await?;
/// schema.commit().await?;
///
/// assert!(backend.schema().await?.contains("entity person"));
/// # Ok(())
/// # }
/// ```
pub struct MemoryBackend {
    store: Arc<Store>,
    /// Set by [`close`](Backend::close): this connection begins nothing more.
    closed: AtomicBool,
}

impl MemoryBackend {
    /// A new connection to the database of `store`.
    pub(crate) const fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            closed: AtomicBool::new(false),
        }
    }

    /// Refuses when this connection was closed.
    fn open(&self) -> TypeqlResult<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(TypeqlError::Connection {
                detail: CONNECTION_CLOSED.to_owned(),
            });
        }
        Ok(())
    }
}

impl fmt::Debug for MemoryBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryBackend")
            .field("open", &!self.closed.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl Backend for MemoryBackend {
    #[instrument(level = "debug", skip(self, options), fields(timeout = ?options.timeout, schema_lock_timeout = ?options.schema_lock_timeout))]
    async fn begin(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        self.open()?;
        let store = Arc::clone(&self.store);
        let lock_timeout = options.schema_lock_timeout.unwrap_or(SCHEMA_LOCK_TIMEOUT);
        let transaction =
            blocking(move || EngineTransaction::open(store, kind, lock_timeout)).await?;
        Ok(Box::new(MemoryTransaction::new(
            transaction,
            options.timeout.unwrap_or(TRANSACTION_TIMEOUT),
        )))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        self.open()
    }

    #[instrument(level = "debug", skip(self))]
    async fn schema(&self) -> TypeqlResult<String> {
        self.open()?;
        let store = Arc::clone(&self.store);
        blocking(move || store.schema()).await
    }

    async fn close(&self) {
        debug!("memory connection closed");
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// One transaction of the engine, under the seam.
struct MemoryTransaction {
    /// Shared with the operation running on the blocking pool, and weakly with the timeout.
    engine: Arc<Mutex<EngineTransaction>>,
    /// The task that ends the transaction at its timeout, stopped when the transaction ends.
    timeout: AbortHandle,
}

impl MemoryTransaction {
    fn new(transaction: EngineTransaction, timeout: Duration) -> Self {
        let engine = Arc::new(Mutex::new(transaction));
        let timeout = tokio::spawn(expire_after(Arc::downgrade(&engine), timeout)).abort_handle();
        Self { engine, timeout }
    }

    /// Runs `work` on the engine's transaction, on the blocking pool.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut EngineTransaction) -> TypeqlResult<T> + Send + 'static,
    ) -> TypeqlResult<T> {
        let engine = Arc::clone(&self.engine);
        blocking(move || work(&mut locked(&engine))).await
    }
}

impl Drop for MemoryTransaction {
    fn drop(&mut self) {
        self.timeout.abort();
    }
}

#[async_trait]
impl BackendTransaction for MemoryTransaction {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        let query = query.clone();
        self.run(move |engine| engine.query(&query)).await
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        self.run(EngineTransaction::commit).await
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        self.run(EngineTransaction::rollback).await
    }

    async fn close(self: Box<Self>) -> TypeqlResult<()> {
        self.run(EngineTransaction::close).await
    }
}

/// Ends the transaction once `timeout` has passed, if it is still held.
async fn expire_after(engine: Weak<Mutex<EngineTransaction>>, timeout: Duration) {
    sleep(timeout).await;
    let Some(engine) = engine.upgrade() else {
        return;
    };
    // The lock is held by a query for as long as the query runs.
    let ended = spawn_blocking(move || locked(&engine).expire()).await;
    if let Err(panic) = ended {
        error!(%panic, "ending a memory transaction at its timeout panicked");
    }
}

/// The engine's transaction. A lock poisoned by a panic of the engine is taken all the same:
/// the transaction was marked ended before the engine was called.
fn locked(engine: &Mutex<EngineTransaction>) -> MutexGuard<'_, EngineTransaction> {
    engine.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs the engine's `work` on Tokio's blocking pool.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> TypeqlResult<T> + Send + 'static,
) -> TypeqlResult<T> {
    match spawn_blocking(work).await {
        Ok(outcome) => outcome,
        Err(panic) => {
            error!(%panic, "the TypeDB engine panicked");
            Err(TypeqlError::Server {
                code: String::new(),
                detail: panicked(&panic.to_string()),
            })
        }
    }
}

/// What a developer is told of a `panic` of the engine: that it panicked and with what, and
/// for a panic this crate knows, which defect of TypeDB it is and what to write instead.
fn panicked(panic: &str) -> String {
    let said = format!("the in-process TypeDB engine panicked: {panic}");
    let past_a_row =
        panic.contains("range end index ") && panic.contains(" out of range for slice of length ");
    if past_a_row {
        format!("{said}. {JOIN_IN_A_BRANCH}")
    } else {
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_copied_past_its_buffer_is_named_as_the_known_defect() {
        let said = panicked(
            "task 7 panicked with message \"range end index 4 out of range for slice of length 3\"",
        );

        assert!(
            said.starts_with("the in-process TypeDB engine panicked: task 7"),
            "{said}"
        );
        assert!(said.contains("typedb/typedb/issues/8128"), "{said}");
        assert!(said.contains("A TypeDB server exits on it"), "{said}");
        assert!(
            said.contains("leave one statement in each branch"),
            "{said}"
        );
    }

    #[test]
    fn any_other_panic_is_told_as_it_was_raised() {
        let panic = "task 7 panicked with message \"assertion failed: num_input_variables > 0\"";

        assert_eq!(
            panicked(panic),
            format!("the in-process TypeDB engine panicked: {panic}")
        );
    }
}
