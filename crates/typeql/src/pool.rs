//! [`TypeqlPool`]: the handle everything is done through.

use std::sync::Arc;

use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::{TypeqlDb, TypeqlEntity, TypeqlRelation};
use fundamental_db::{
    ConnectionPool, DatabaseError, DatabaseResult, HealthCheck, PoolStatus, TransactionOptions,
    Transactional,
};
use tokio::time::sleep;
use tracing::{debug, info, instrument, warn};

use crate::{
    Backend, ConflictRetry, DriverBackend, Snapshot, TransactionKind, TypeqlConfig,
    TypeqlDefinition, TypeqlError, TypeqlRelationRepository, TypeqlRepository, TypeqlResult,
    TypeqlTransaction,
};

/// A handle on one TypeDB database: the place transactions and repositories come from.
///
/// Cheap to clone; every clone shares the one [`Backend`]. A pool built by
/// [`connect`](Self::connect) runs on the official driver, one built by
/// [`from_backend`](Self::from_backend) on whatever engine it is given, and nothing above the
/// pool can tell which.
#[derive(Clone)]
pub struct TypeqlPool {
    backend: Arc<dyn Backend>,
    retry: ConflictRetry,
}

impl TypeqlPool {
    /// Connects to the database `config` names, over the official driver, and checks that it
    /// answers.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] when the configuration cannot open a connection or the
    /// database does not exist, [`TypeqlError::Connection`] when the server does not answer.
    #[instrument(level = "debug", skip_all, fields(op = "connect", address = %config.address, database = %config.database), err(level = "debug", Debug))]
    pub async fn connect(config: &TypeqlConfig) -> TypeqlResult<Self> {
        let backend = DriverBackend::connect(config).await?;
        backend.ping().await?;
        Ok(Self::from_backend(backend).with_retry(config.retry.clone()))
    }

    /// A pool over `backend`, with the default [`ConflictRetry`].
    #[must_use]
    pub fn from_backend(backend: impl Backend) -> Self {
        Self {
            backend: Arc::new(backend),
            retry: ConflictRetry::default(),
        }
    }

    /// Sets how a conflicting [`transaction`](Self::transaction) is run again.
    #[must_use]
    pub fn with_retry(mut self, retry: ConflictRetry) -> Self {
        self.retry = retry;
        self
    }

    /// Opens a transaction of `kind`. It is the caller's to commit or roll back.
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] when the schema lock `kind` needs is held, otherwise the
    /// backend's error.
    #[instrument(
        level = "debug",
        skip(self),
        fields(op = "begin"),
        err(level = "debug", Debug)
    )]
    pub async fn begin(&self, kind: TransactionKind) -> TypeqlResult<TypeqlTransaction> {
        let inner = self.backend.begin(kind).await?;
        Ok(TypeqlTransaction::new(inner, kind))
    }

    /// Runs `work` in a write transaction: committed when it returns `Ok`, rolled back when
    /// it returns `Err`.
    ///
    /// When a query or the commit is refused as an isolation conflict, or the transaction
    /// could not be opened for a held schema lock, nothing was written, and `work` is run
    /// again in a new transaction after a wait, up to the pool's [`ConflictRetry`]. So `work`
    /// may run several times, each run a clone of it: effects outside the database belong
    /// after this call returns.
    ///
    /// ```no_run
    /// # use fundamental_typeql::{Query, TypeqlError, TypeqlPool};
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let people = pool
    ///     .transaction(async |tx| {
    ///         tx.query(&Query::new("insert $p isa person;")).await?;
    ///         tx.query(&Query::new("match $p isa person; reduce $c = count;")).await
    ///     })
    ///     .await?;
    /// # let _ = people;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// `work`'s error, or the error of beginning or committing, once it is not a conflict or
    /// the reruns are spent.
    #[instrument(level = "debug", skip_all, fields(op = "transaction"))]
    pub async fn transaction<F, T, E>(&self, work: F) -> Result<T, E>
    where
        F: AsyncFnOnce(&TypeqlTransaction) -> Result<T, E> + Clone,
        E: From<TypeqlError>,
    {
        let mut attempt = 1_u32;
        loop {
            let (outcome, rerunnable) = self.run_once(work.clone()).await;
            let error = match outcome {
                Ok(value) => {
                    if attempt > 1 {
                        info!(attempt, "transaction committed after a rerun");
                    }
                    return Ok(value);
                }
                Err(error) => error,
            };
            if !rerunnable {
                return Err(error);
            }
            if attempt > self.retry.max_retries {
                warn!(
                    attempts = attempt,
                    max_retries = self.retry.max_retries,
                    "reruns spent; the conflict reaches the caller"
                );
                return Err(error);
            }
            let delay = self.retry.delay(attempt);
            warn!(
                attempt,
                max_retries = self.retry.max_retries,
                delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                "transaction conflict; running it again"
            );
            sleep(delay).await;
            attempt += 1;
        }
    }

    /// One begin, run, and commit or rollback. The flag says whether nothing was written and
    /// the work may run again.
    async fn run_once<F, T, E>(&self, work: F) -> (Result<T, E>, bool)
    where
        F: AsyncFnOnce(&TypeqlTransaction) -> Result<T, E>,
        E: From<TypeqlError>,
    {
        let tx = match self.begin(TransactionKind::Write).await {
            Ok(tx) => tx,
            Err(error) => {
                let rerunnable = error.is_retryable();
                return (Err(E::from(error)), rerunnable);
            }
        };
        match work(&tx).await {
            Ok(value) => match tx.commit().await {
                Ok(()) => (Ok(value), false),
                Err(error) => {
                    let rerunnable = error.is_conflict();
                    (Err(E::from(error)), rerunnable)
                }
            },
            Err(error) => {
                // Read before the rollback consumes the transaction: `E` may have flattened it.
                let rerunnable = tx.conflicted();
                discard(tx).await;
                (Err(error), rerunnable)
            }
        }
    }

    /// Runs `work` in a read transaction, and closes it.
    pub(crate) async fn read<F, T>(&self, work: F) -> TypeqlResult<T>
    where
        F: AsyncFnOnce(&TypeqlTransaction) -> TypeqlResult<T>,
    {
        let tx = self.begin(TransactionKind::Read).await?;
        let outcome = work(&tx).await;
        discard(tx).await;
        outcome
    }

    /// Declares `E`'s attribute types and its entity type, in a schema transaction of its own.
    ///
    /// Enough to give a test or a first run its schema: `define` changes nothing that is
    /// already declared the same way, so it is safe to repeat. It is not a migration: it
    /// never removes or changes a type, a supertype named by `E` must be defined before it,
    /// and a relation `E` plays a role in must exist. Schema migrations are their own tool.
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] while another schema transaction is open, or a
    /// [`TypeqlError`] when the server refuses the definition.
    #[instrument(level = "debug", skip(self), fields(op = "define", entity = E::TYPE.label), err(level = "debug", Debug))]
    pub async fn define<E: TypeqlEntity>(&self) -> TypeqlResult<()> {
        let tx = self.begin(TransactionKind::Schema).await?;
        match tx.define::<E>().await {
            Ok(()) => tx.commit().await,
            Err(error) => {
                discard(tx).await;
                Err(error)
            }
        }
    }

    /// A repository of `E`. Each of its operations runs in a transaction of its own.
    #[must_use]
    pub fn repository<E>(&self) -> TypeqlRepository<'static, E>
    where
        E: TypeqlEntity,
        E::Id: OwnedField,
    {
        TypeqlRepository::on(self.clone())
    }

    /// Declares `R`'s attribute types and its relation type, in a schema transaction of its
    /// own.
    ///
    /// As [`define`](Self::define) for an entity: safe to repeat, and not a migration. A
    /// relation needs nothing of the entities that play its roles, while an entity that plays
    /// a role needs the relation: define the relation first, or everything together with
    /// [`schema`](Self::schema).
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] while another schema transaction is open, or a
    /// [`TypeqlError`] when the server refuses the definition.
    #[instrument(level = "debug", skip(self), fields(op = "define_relation", relation = R::TYPE.label), err(level = "debug", Debug))]
    pub async fn define_relation<R: TypeqlRelation>(&self) -> TypeqlResult<()> {
        let tx = self.begin(TransactionKind::Schema).await?;
        match tx.define_relation::<R>().await {
            Ok(()) => tx.commit().await,
            Err(error) => {
                discard(tx).await;
                Err(error)
            }
        }
    }

    /// Several models to define together, in one schema transaction and in an order TypeDB
    /// accepts whatever order they are listed in. See [`TypeqlDefinition`].
    pub fn definition(&self) -> TypeqlDefinition {
        TypeqlDefinition::on(self.clone())
    }

    /// A repository of the relation `R`. Each of its operations runs in a transaction of its
    /// own.
    #[must_use]
    pub fn relations<R: TypeqlRelation>(&self) -> TypeqlRelationRepository<'static, R> {
        TypeqlRelationRepository::on(self.clone())
    }

    /// Proves the database answers.
    ///
    /// # Errors
    /// The backend's error when it does not.
    #[instrument(
        level = "debug",
        skip(self),
        fields(op = "ping"),
        err(level = "debug", Debug)
    )]
    pub async fn ping(&self) -> TypeqlResult<()> {
        self.backend.ping().await
    }

    /// The database's whole schema as TypeQL text, as last committed: one `define` query, or
    /// an empty string when nothing is declared.
    ///
    /// # Errors
    /// The backend's error when the database cannot be asked.
    #[instrument(
        level = "debug",
        skip(self),
        fields(op = "schema"),
        err(level = "debug", Debug)
    )]
    pub async fn schema(&self) -> TypeqlResult<String> {
        self.backend.schema().await
    }

    /// Whether the database can be reached right now, as a readiness probe asks it.
    ///
    /// # Errors
    /// The backend's error, as a [`DatabaseError`], when it cannot.
    pub async fn health_check(&self) -> DatabaseResult<()> {
        self.ping().await.map_err(DatabaseError::from)
    }

    /// What the pool holds: one connection, which carries every transaction. The driver does
    /// not count them, so nothing else is measured.
    #[must_use]
    pub const fn status(&self) -> PoolStatus {
        PoolStatus {
            active: None,
            idle: None,
            max: 1,
            min: None,
            pending: None,
        }
    }

    /// Closes the connection every clone of this pool shares.
    pub async fn close(&self) {
        debug!("closing the TypeDB pool");
        self.backend.close().await;
    }
}

impl std::fmt::Debug for TypeqlPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypeqlPool")
            .field("retry", &self.retry)
            .finish_non_exhaustive()
    }
}

impl HealthCheck for TypeqlPool {
    async fn health_check(&self) -> DatabaseResult<()> {
        Self::health_check(self).await
    }
}

impl ConnectionPool<TypeqlDb> for TypeqlPool {
    type Config = TypeqlConfig;

    async fn connect(config: &Self::Config) -> DatabaseResult<Self> {
        Self::connect(config).await.map_err(Into::into)
    }

    fn status(&self) -> PoolStatus {
        Self::status(self)
    }

    async fn close(&self) {
        Self::close(self).await;
    }

    async fn health_check(&self) -> DatabaseResult<()> {
        Self::health_check(self).await
    }
}

impl Transactional<TypeqlDb> for TypeqlPool {
    type Transaction = TypeqlTransaction;
    type Isolation = Snapshot;

    /// Begins a write transaction, or a read one when `options` is read-only.
    ///
    /// A per-transaction `timeout_ms` is refused: TypeDB's transaction timeout is set for the
    /// whole pool, by [`TypeqlConfig::transaction_timeout`].
    async fn begin_with(
        &self,
        options: TransactionOptions<Snapshot>,
    ) -> DatabaseResult<TypeqlTransaction> {
        if options.timeout_ms.is_some() {
            return Err(TypeqlError::Config {
                reason: "a per-transaction timeout is not supported; set \
                         `TypeqlConfig::transaction_timeout`"
                    .to_owned(),
            }
            .into());
        }
        let kind = if options.read_only {
            TransactionKind::Read
        } else {
            TransactionKind::Write
        };
        Self::begin(self, kind).await.map_err(Into::into)
    }
}

/// Rolls back a transaction that will not be committed. Its work's outcome is the one that
/// matters, so a failed rollback is only reported.
async fn discard(tx: TypeqlTransaction) {
    if let Err(error) = tx.rollback().await {
        warn!(?error, "rollback after a failed transaction failed");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use async_trait::async_trait;
    use fundamental_core::Error as _;

    use super::*;
    use crate::{Answer, BackendTransaction, Query};

    /// What a scripted backend saw, in order.
    #[derive(Default)]
    struct Script {
        events: Mutex<Vec<String>>,
        /// How many commits are still refused as a conflict.
        conflicts: AtomicU32,
        /// How many begins are still refused for the schema lock.
        locked: AtomicU32,
        unreachable: bool,
    }

    impl Script {
        fn record(&self, event: &str) {
            self.events.lock().expect("events").push(event.to_owned());
        }

        fn events(&self) -> Vec<String> {
            self.events.lock().expect("events").clone()
        }
    }

    struct Scripted(Arc<Script>);

    /// An error that forgot what it was.
    #[derive(Debug)]
    struct Flat;

    impl From<TypeqlError> for Flat {
        fn from(_: TypeqlError) -> Self {
            Self
        }
    }

    struct ScriptedTransaction(Arc<Script>);

    /// One fewer of `counter` if any are left.
    fn take(counter: &AtomicU32) -> bool {
        counter
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok()
    }

    #[async_trait]
    impl Backend for Scripted {
        async fn begin(&self, kind: TransactionKind) -> TypeqlResult<Box<dyn BackendTransaction>> {
            if take(&self.0.locked) {
                self.0.record("locked");
                return Err(TypeqlError::from_server_codes(["TXN2"], "schema lock"));
            }
            self.0.record(&format!("begin {kind}"));
            Ok(Box::new(ScriptedTransaction(Arc::clone(&self.0))))
        }

        async fn ping(&self) -> TypeqlResult<()> {
            if self.0.unreachable {
                return Err(TypeqlError::Connection {
                    detail: "refused".to_owned(),
                });
            }
            Ok(())
        }

        async fn schema(&self) -> TypeqlResult<String> {
            Ok(String::new())
        }

        async fn close(&self) {
            self.0.record("close");
        }
    }

    #[async_trait]
    impl BackendTransaction for ScriptedTransaction {
        async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
            self.0.record(query.body());
            if query.body() == "conflict" {
                return Err(TypeqlError::from_server_codes(["STC2"], "conflict"));
            }
            Ok(Answer::Done)
        }

        async fn commit(self: Box<Self>) -> TypeqlResult<()> {
            if take(&self.0.conflicts) {
                self.0.record("commit refused");
                return Err(TypeqlError::from_server_codes(["STC2"], "conflict"));
            }
            self.0.record("commit");
            Ok(())
        }

        async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
            self.0.record("rollback");
            Ok(())
        }
    }

    fn pool(script: Script) -> (TypeqlPool, Arc<Script>) {
        let script = Arc::new(script);
        let quick = ConflictRetry::new()
            .max_retries(2)
            .base_delay(Duration::from_millis(1));
        let pool = TypeqlPool::from_backend(Scripted(Arc::clone(&script))).with_retry(quick);
        (pool, script)
    }

    async fn write(pool: &TypeqlPool, body: &'static str) -> TypeqlResult<()> {
        pool.transaction(async |tx| tx.query(&Query::new(body)).await.map(|_| ()))
            .await
    }

    #[tokio::test]
    async fn work_that_succeeds_is_committed_once() {
        let (pool, script) = pool(Script::default());
        write(&pool, "insert").await.expect("committed");
        assert_eq!(script.events(), ["begin write", "insert", "commit"]);
    }

    #[tokio::test]
    async fn work_that_fails_is_rolled_back_and_not_run_again() {
        let (pool, script) = pool(Script::default());
        let refused: TypeqlResult<()> = pool
            .transaction(async |tx| {
                tx.query(&Query::new("insert")).await?;
                Err(TypeqlError::NotFound { entity: "person" })
            })
            .await;
        assert!(matches!(refused, Err(TypeqlError::NotFound { .. })));
        assert_eq!(script.events(), ["begin write", "insert", "rollback"]);
    }

    #[tokio::test]
    async fn a_commit_conflict_runs_the_work_again_until_it_commits() {
        let (pool, script) = pool(Script {
            conflicts: AtomicU32::new(2),
            ..Script::default()
        });
        write(&pool, "insert")
            .await
            .expect("committed on the third run");
        assert_eq!(
            script.events(),
            [
                "begin write",
                "insert",
                "commit refused",
                "begin write",
                "insert",
                "commit refused",
                "begin write",
                "insert",
                "commit"
            ]
        );
    }

    #[tokio::test]
    async fn a_conflict_that_outlasts_the_reruns_reaches_the_caller() {
        let (pool, script) = pool(Script {
            conflicts: AtomicU32::new(9),
            ..Script::default()
        });
        let refused = write(&pool, "insert").await.expect_err("spent");
        assert!(refused.is_conflict());
        let runs = script
            .events()
            .iter()
            .filter(|event| *event == "insert")
            .count();
        assert_eq!(runs, 3, "the first run and two reruns");
    }

    #[tokio::test]
    async fn a_query_conflict_is_seen_even_when_the_work_flattens_its_error() {
        let (pool, script) = pool(Script::default());
        let refused: Result<(), Flat> = pool
            .transaction(async |tx| {
                tx.query(&Query::new("conflict"))
                    .await
                    .map(|_| ())
                    .map_err(Flat::from)
            })
            .await;
        assert!(refused.is_err());
        let rollbacks = script
            .events()
            .iter()
            .filter(|event| *event == "rollback")
            .count();
        assert_eq!(rollbacks, 3, "run three times, rolled back each time");
    }

    #[tokio::test]
    async fn a_held_schema_lock_at_begin_is_waited_out() {
        let (pool, script) = pool(Script {
            locked: AtomicU32::new(1),
            ..Script::default()
        });
        write(&pool, "insert")
            .await
            .expect("committed on the second run");
        assert_eq!(
            script.events(),
            ["locked", "begin write", "insert", "commit"]
        );
    }

    #[tokio::test]
    async fn a_read_is_closed_and_never_committed() {
        let (pool, script) = pool(Script::default());
        pool.read(async |tx| tx.query(&Query::new("match")).await)
            .await
            .expect("read");
        assert_eq!(script.events(), ["begin read", "match", "rollback"]);
    }

    #[tokio::test]
    async fn the_generic_begin_opens_a_read_or_a_write_transaction() {
        let (pool, script) = pool(Script::default());
        let write = Transactional::begin(&pool, Snapshot).await.expect("begun");
        assert_eq!(write.kind(), TransactionKind::Write);
        let read = pool
            .begin_with(TransactionOptions::new(Snapshot).read_only())
            .await
            .expect("begun");
        assert_eq!(read.kind(), TransactionKind::Read);
        assert_eq!(script.events(), ["begin write", "begin read"]);
    }

    #[tokio::test]
    async fn a_per_transaction_timeout_is_refused_and_not_ignored() {
        let (pool, script) = pool(Script::default());
        let refused = pool
            .begin_with(TransactionOptions::new(Snapshot).timeout(500))
            .await
            .expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_015");
        assert!(script.events().is_empty());
    }

    #[tokio::test]
    async fn the_health_check_is_the_backends_ping() {
        let (healthy, _) = pool(Script::default());
        healthy.health_check().await.expect("reachable");
        let (down, _) = pool(Script {
            unreachable: true,
            ..Script::default()
        });
        let refused = HealthCheck::health_check(&down)
            .await
            .expect_err("unreachable");
        assert_eq!(refused.error_code(), "TYPEQL_008");
        assert_eq!(refused.http_status_code(), 503);
    }

    #[tokio::test]
    async fn closing_reaches_the_backend_and_the_status_counts_one_connection() {
        let (pool, script) = pool(Script::default());
        assert_eq!(pool.status().max, 1);
        assert_eq!(pool.status().active, None);
        ConnectionPool::close(&pool).await;
        assert_eq!(script.events(), ["close"]);
    }
}
