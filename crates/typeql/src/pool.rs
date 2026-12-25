//! [`TypeqlPool`]: the handle everything is done through.

use std::sync::Arc;
use std::time::Duration;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::{TypeqlDb, TypeqlEntity, TypeqlRelation};
use fundamental_db::{
    ConnectionPool, DatabaseError, DatabaseMetrics, DatabaseResult, HealthCheck, PoolStatus,
    TransactionOptions, Transactional,
};
#[cfg(feature = "encryption")]
use fundamental_encryption::SharedKeyManager;
use fundamental_secrets::RenewerHandle;
use tokio::time::sleep;
use tracing::{debug, info, instrument, warn};

use crate::sealer::Sealer;
use crate::telemetry::Telemetry;
use crate::{
    AsQuery, Backend, BeginOptions, ConflictRetry, DriverBackend, PendingQuery, Snapshot,
    TransactionKind, TypeqlConfig, TypeqlDefinition, TypeqlError, TypeqlRelationRepository,
    TypeqlRepository, TypeqlResult, TypeqlTransaction,
};

/// The retry label of a rerun whose refusal named no server code: a conflict seen by a query.
const CONFLICT_CODE: &str = "STC2";

/// A handle on one TypeDB database: the place transactions and repositories come from.
///
/// Cheap to clone; every clone shares the one [`Backend`]. A pool built by
/// [`connect`](Self::connect) runs on the official driver, one built by
/// [`from_backend`](Self::from_backend) on whatever engine it is given, and nothing above the
/// pool can tell which.
///
/// A pool whose credential is leased from Vault keeps the lease with it: the credential is
/// renewed and rotated for as long as the pool, a clone of it, or a repository taken out of it
/// is held, whether or not the [`TypeqlConnections`](crate::TypeqlConnections) it came from
/// still is. When the last of them is dropped the renewal stops, and the lease runs out at its
/// TTL; [`close`](Self::close) revokes it at once.
#[derive(Clone)]
pub struct TypeqlPool {
    backend: Arc<dyn Backend>,
    retry: ConflictRetry,
    /// The spans, the metrics and the slow-query record of everything done through the pool.
    telemetry: Telemetry,
    /// The key manager the encrypted fields of its models are sealed and opened with.
    sealer: Sealer,
    /// The renewal of the lease its credential runs on, stopped when the last holder is dropped.
    lease: Option<Arc<RenewerHandle>>,
}

impl TypeqlPool {
    /// Connects to the database `config` names, over the official driver, and checks that it
    /// answers.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] when the configuration cannot open a connection or the
    /// database does not exist, [`TypeqlError::Connection`] when the server does not answer.
    #[instrument(level = "debug", skip_all, fields(op = "connect", address = %config.address, database = %config.database), err(level = "trace", Debug))]
    pub async fn connect(config: &TypeqlConfig) -> TypeqlResult<Self> {
        let backend = DriverBackend::connect(config).await?;
        backend.ping().await?;
        Ok(Self::from_backend(backend).configured(config))
    }

    /// Takes from `config` what a pool is told above its backend: how a conflict is run
    /// again, when a query is slow, and the database's name for spans and metrics.
    ///
    /// For a pool over a backend that was connected apart from it, as a registry does to
    /// keep the backend's handle.
    #[must_use]
    pub fn configured(self, config: &TypeqlConfig) -> Self {
        self.with_retry(config.retry.clone())
            .with_slow_query_threshold(config.slow_query_threshold)
            .with_database_name(&config.database)
    }

    /// A pool over `backend`, with the default [`ConflictRetry`].
    #[must_use]
    pub fn from_backend(backend: impl Backend) -> Self {
        Self {
            backend: Arc::new(backend),
            retry: ConflictRetry::default(),
            telemetry: Telemetry::new(),
            sealer: Sealer::default(),
            lease: None,
        }
    }

    /// This pool keeping `lease` renewed for as long as it, or a clone of it, is held.
    #[must_use]
    pub(crate) fn leased(mut self, lease: Arc<RenewerHandle>) -> Self {
        self.lease = Some(lease);
        self
    }

    /// Attaches the key manager the encrypted fields of this pool's models are sealed and
    /// opened with. Without one, a model with an encrypted field is refused with
    /// [`TypeqlError::NoKeyManager`] where it is first written or read.
    #[cfg(feature = "encryption")]
    #[must_use]
    pub fn with_key_manager(mut self, key_manager: SharedKeyManager) -> Self {
        self.sealer = Sealer::with(key_manager);
        self
    }

    /// The attached key manager, if any.
    #[cfg(feature = "encryption")]
    #[must_use]
    pub const fn key_manager(&self) -> Option<&SharedKeyManager> {
        self.sealer.keys()
    }

    /// This pool with `sealer`, unless it has a key manager of its own.
    pub(crate) fn sealing(mut self, sealer: &Sealer) -> Self {
        if !self.sealer.holds_keys() {
            self.sealer = sealer.clone();
        }
        self
    }

    /// What seals and opens the encrypted fields of this pool's models.
    pub(crate) const fn sealer(&self) -> &Sealer {
        &self.sealer
    }

    /// Sets how a conflicting [`transaction`](Self::transaction) is run again.
    #[must_use]
    pub fn with_retry(mut self, retry: ConflictRetry) -> Self {
        self.retry = retry;
        self
    }

    /// Attaches the collector everything done through this pool is recorded to: each query by
    /// its kind and its outcome, each write transaction's end, each rerun of a conflict.
    ///
    /// Recorded above the backend, so a pool over any engine reports the same way. A clone
    /// made before this call records nothing: attach the collector, then hand the pool out.
    #[must_use]
    pub fn with_metrics(mut self, metrics: Arc<dyn DatabaseMetrics>) -> Self {
        self.telemetry.set_metrics(metrics);
        self
    }

    /// The attached metrics collector, if any.
    #[must_use]
    pub const fn metrics(&self) -> Option<&Arc<dyn DatabaseMetrics>> {
        self.telemetry.metrics()
    }

    /// Sets the elapsed time above which a query is also recorded as slow: counted by the
    /// collector, and logged with its TypeQL text, its duration and its outcome.
    ///
    /// The text is the query as it was sent. It names the variables values were bound to and
    /// never holds the values; a literal written into a query by hand is part of its text.
    #[must_use]
    pub const fn with_slow_query_threshold(mut self, threshold: Duration) -> Self {
        self.telemetry.set_slow_after(threshold);
        self
    }

    /// The elapsed time above which a query is also recorded as slow.
    #[must_use]
    pub const fn slow_query_threshold(&self) -> Duration {
        self.telemetry.slow_after()
    }

    /// Sets the database's name, as spans (`db.name`) and metrics (the `database` label) carry
    /// it. [`connect`](Self::connect) sets it from the configuration.
    #[must_use]
    pub fn with_database_name(mut self, database: &str) -> Self {
        self.telemetry.set_database(database);
        self
    }

    /// The database's name, or empty for a pool that was given none.
    #[must_use]
    pub fn database_name(&self) -> &str {
        self.telemetry.database()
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
        err(level = "trace", Debug)
    )]
    pub async fn begin(&self, kind: TransactionKind) -> TypeqlResult<TypeqlTransaction> {
        self.open(kind, &BeginOptions::new()).await
    }

    /// Opens a transaction of `kind` under the limits of `options`, over the ones the pool
    /// was configured with. It is the caller's to commit or roll back.
    ///
    /// ```no_run
    /// # use std::time::Duration;
    /// # use fundamental_typeql::{BeginOptions, TransactionKind, TypeqlError, TypeqlPool};
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let quick = BeginOptions::new().timeout(Duration::from_secs(2));
    /// let tx = pool.begin_with_options(TransactionKind::Write, &quick).await?;
    /// tx.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] when the schema lock `kind` needs is held, otherwise the
    /// backend's error.
    #[instrument(
        level = "debug",
        skip(self),
        fields(op = "begin"),
        err(level = "trace", Debug)
    )]
    pub async fn begin_with_options(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<TypeqlTransaction> {
        self.open(kind, options).await
    }

    /// Opens a transaction in its span, observed by the pool's telemetry.
    async fn open(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<TypeqlTransaction> {
        let begin = self.backend.begin(kind, options);
        let inner = self.telemetry.step("begin", begin).await?;
        let opened = TypeqlTransaction::observed(inner, kind, self.telemetry.clone());
        Ok(opened.sealing(self.sealer.clone()))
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
            let (outcome, rerun) = self.run_once(work.clone()).await;
            let error = match outcome {
                Ok(value) => {
                    if attempt > 1 {
                        info!(attempt, "transaction committed after a rerun");
                    }
                    return Ok(value);
                }
                Err(error) => error,
            };
            let Some(code) = rerun else {
                return Err(error);
            };
            if attempt > self.retry.max_retries {
                self.telemetry.retries_spent(&code);
                warn!(
                    attempts = attempt,
                    max_retries = self.retry.max_retries,
                    "reruns spent; the conflict reaches the caller"
                );
                return Err(error);
            }
            self.telemetry.retried(&code);
            let delay = self.retry.delay(attempt);
            warn!(
                attempt,
                code,
                max_retries = self.retry.max_retries,
                delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                "transaction conflict; running it again"
            );
            sleep(delay).await;
            attempt += 1;
        }
    }

    /// One begin, run, and commit or rollback. With the outcome comes the server's code of a
    /// refusal after which nothing was written, so the work may run again; `None` when it
    /// may not.
    async fn run_once<F, T, E>(&self, work: F) -> (Result<T, E>, Option<String>)
    where
        F: AsyncFnOnce(&TypeqlTransaction) -> Result<T, E>,
        E: From<TypeqlError>,
    {
        let tx = match self.begin(TransactionKind::Write).await {
            Ok(tx) => tx,
            Err(error) => {
                let rerun = error.is_retryable().then(|| rerun_code(&error));
                return (Err(E::from(error)), rerun);
            }
        };
        match work(&tx).await {
            Ok(value) => match tx.commit().await {
                Ok(()) => (Ok(value), None),
                Err(error) => {
                    let rerun = error.is_conflict().then(|| rerun_code(&error));
                    (Err(E::from(error)), rerun)
                }
            },
            Err(error) => {
                // Read before the rollback consumes the transaction: `E` may have flattened it.
                let rerun = tx.conflicted().then(|| CONFLICT_CODE.to_owned());
                discard(tx).await;
                (Err(error), rerun)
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

    /// `query`, about to run in a transaction of its own: a [`Query`](crate::Query), or the
    /// [`TypedQuery`](crate::TypedQuery) `typeql!` makes.
    ///
    /// The transaction is the kind the query's stages need: a write one, committed and run
    /// again on a conflict as [`transaction`](Self::transaction) does, when any stage
    /// inserts, puts, updates or deletes; a read one otherwise. Awaited, the query answers its
    /// whole [`Answer`](crate::Answer); [`rows`](PendingQuery::rows),
    /// [`tuples`](PendingQuery::tuples) and [`documents`](PendingQuery::documents) read the
    /// answer into types instead.
    ///
    /// ```no_run
    /// # use fundamental_typeql::{TypeqlError, TypeqlPool, typeql};
    /// # async fn example(pool: &TypeqlPool, name: &str) -> Result<(), TypeqlError> {
    /// let query = typeql! { match $p isa person, has name $n; $n == {name}; select $n; };
    /// let names: Vec<(String,)> = pool.query(&query).tuples().await?;
    /// # let _ = names;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// When it runs: [`TypeqlError::SchemaQuery`] for a `define`, `redefine` or `undefine`,
    /// which belong in a [migration](crate::migration); [`TypeqlError::InvalidQuery`] for text
    /// that is not TypeQL; otherwise what the transaction refuses.
    pub fn query<'a, Q>(&'a self, query: &'a Q) -> PendingQuery<'a, Q::Selected>
    where
        Q: AsQuery + ?Sized,
    {
        PendingQuery::on_pool(self, query)
    }

    /// Declares `E`'s attribute types and its entity type, in a schema transaction of its own.
    ///
    /// Enough to give a test or a first run its schema: `define` changes nothing that is
    /// already declared the same way, so it is safe to repeat. It is not a migration: it
    /// never removes or changes a type, and a supertype named by `E` must be defined before
    /// it. Schema migrations are their own tool.
    ///
    /// A relation `E` plays a role in need not be defined first: each is declared with `E`
    /// as `relation <label>, relates <role>;`, which is enough for TypeDB to accept the
    /// player and changes nothing of a relation that exists. The relation's own definition,
    /// by [`define_relation`](Self::define_relation) or [`definition`](Self::definition),
    /// adds the rest to it; until then it has that one role and owns nothing.
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] while another schema transaction is open, or a
    /// [`TypeqlError`] when the server refuses the definition.
    #[instrument(level = "debug", skip(self), fields(op = "define", entity = E::TYPE.label), err(level = "trace", Debug))]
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
    /// relation needs nothing of the entities that play its roles, and may be defined before
    /// or after them; a supertype named by `R` must be defined before it. A role `R` itself
    /// plays in another relation is declared with it, as [`define`](Self::define) does.
    ///
    /// # Errors
    /// [`TypeqlError::SchemaLocked`] while another schema transaction is open, or a
    /// [`TypeqlError`] when the server refuses the definition.
    #[instrument(level = "debug", skip(self), fields(op = "define_relation", relation = R::TYPE.label), err(level = "trace", Debug))]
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
        err(level = "trace", Debug)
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

    /// Closes the connection every clone of this pool shares, and revokes the leased
    /// credential it ran on, if it leased one.
    pub async fn close(&self) {
        debug!(leased = self.lease.is_some(), "closing the TypeDB pool");
        self.backend.close().await;
        if let Some(lease) = &self.lease {
            lease.shutdown().await;
        }
    }
}

impl std::fmt::Debug for TypeqlPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypeqlPool")
            .field("retry", &self.retry)
            .field("telemetry", &self.telemetry)
            .field("leased", &self.lease.is_some())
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
        let kind = if options.read_only {
            TransactionKind::Read
        } else {
            TransactionKind::Write
        };
        let limits = BeginOptions {
            timeout: options.timeout_ms.map(Duration::from_millis),
            ..BeginOptions::new()
        };
        self.begin_with_options(kind, &limits)
            .await
            .map_err(Into::into)
    }
}

/// Rolls back a transaction that will not be committed; a read one, which wrote nothing, is
/// closed. Its work's outcome is the one that matters, so a failed rollback is only reported.
async fn discard(tx: TypeqlTransaction) {
    if let Err(error) = tx.rollback().await {
        // By its codes: the server's own account can quote a value.
        warn!(
            code = error.error_code(),
            server_code = error.server_code(),
            "rollback after a failed transaction failed"
        );
    }
}

/// The label a rerun after `error` is counted under: the server's code, as the siblings
/// label theirs by SQLSTATE.
fn rerun_code(error: &TypeqlError) -> String {
    error.server_code().unwrap_or("unknown").to_owned()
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
        async fn begin(
            &self,
            kind: TransactionKind,
            options: &BeginOptions,
        ) -> TypeqlResult<Box<dyn BackendTransaction>> {
            if take(&self.0.locked) {
                self.0.record("locked");
                return Err(TypeqlError::from_server_codes(["TXN2"], "schema lock"));
            }
            let limits = [
                ("within", options.timeout),
                ("lock", options.schema_lock_timeout),
            ]
            .into_iter()
            .filter_map(|(name, limit)| Some(format!(" {name} {}ms", limit?.as_millis())))
            .collect::<String>();
            self.0.record(&format!("begin {kind}{limits}"));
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

        async fn close(self: Box<Self>) -> TypeqlResult<()> {
            self.0.record("closed");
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
        assert_eq!(script.events(), ["begin read", "match", "closed"]);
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
    async fn a_per_transaction_timeout_reaches_the_backend() {
        let (pool, script) = pool(Script::default());
        let tx = pool
            .begin_with(TransactionOptions::new(Snapshot).timeout(500))
            .await
            .expect("begun");
        assert_eq!(tx.kind(), TransactionKind::Write);
        assert_eq!(script.events(), ["begin write within 500ms"]);
    }

    #[tokio::test]
    async fn the_limits_a_transaction_is_begun_with_reach_the_backend_and_no_other() {
        let (pool, script) = pool(Script::default());
        let limits = BeginOptions::new()
            .timeout(Duration::from_secs(2))
            .schema_lock_timeout(Duration::from_millis(250));
        let schema = pool
            .begin_with_options(TransactionKind::Schema, &limits)
            .await
            .expect("begun");
        discard(schema).await;
        let plain = pool.begin(TransactionKind::Read).await.expect("begun");
        discard(plain).await;
        assert_eq!(
            script.events(),
            [
                "begin schema within 2000ms lock 250ms",
                "rollback",
                "begin read",
                "closed"
            ]
        );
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
