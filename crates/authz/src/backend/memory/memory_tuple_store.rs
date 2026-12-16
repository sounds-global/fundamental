//! [`MemoryTupleStore`]: the relation-tuple store held in a memory database, for an app's tests.

use std::sync::{Arc, Mutex, MutexGuard};

use fundamental_core::model::SqlDb;
use fundamental_db::{IsolationLevel, QueryBuilder, QueryExecutor, Repository};
use fundamental_sql::Repositories as _;
use fundamental_sql_memory::{MemoryDatabase, MemoryTransaction};
use tracing::{Span, debug, instrument, warn};

use super::memory_read_scope::MemoryReadScope;
use crate::backend::sql::{RelationTupleRow, delete_tuples, tuple_reads};
use crate::error::AuthzError;
use crate::schema::{NamespaceName, RelationName};
use crate::tuple::{
    ClockScope, DirectEdge, ObjectRef, RelationTuple, ScopedEval, SubjectRef, TupleStore, WallTime,
};
use crate::zookie::{BackendTag, Consistency, HybridClock, HybridTs};

/// How many times a delete whose commit was refused is run again: the SQL pool's default.
const DELETE_RETRIES: u32 = 3;

/// A relation-tuple store held in a [`MemoryDatabase`], for an app's tests.
///
/// An app's test builds its real authorizer over it (`NativeEngine` with the app's own schema),
/// grants and revokes through the usual API, and gets the decisions production would give in
/// milliseconds, with no container. It reads, writes and deletes as
/// [`SqlTupleStore`](crate::backend::sql::SqlTupleStore) does, holding each tuple as a row of the SQL store's own tuple model in the
/// database the test passes in, so the tuples can sit beside the app's own rows. A test writes a
/// row and its tuple in one transaction of that database with
/// [`write_tuples`](crate::backend::write_tuples); this store reads them once it commits.
///
/// It forgets everything when the database's last clone is dropped, so it is never a
/// production store: turn its `sql-memory` feature on under `[dev-dependencies]` only. Its
/// zookies carry [`BackendTag::Memory`].
///
/// Every read of one evaluation sees the tuples as they stood when the evaluation began. Its
/// clock follows the wall clock until [`set_now`](Self::set_now) fixes it.
///
/// Where it differs from the SQL store: its reads never fail in storage. The rows are held in
/// the process, so there is no server to lose and no table to go missing, and nothing makes the
/// read fail. The SQL store returns such a failure as [`AuthzError::Storage`], never as an
/// absence; test how an app handles that failure over the SQL store.
///
/// ```rust
/// use fundamental_authz::backend::MemoryTupleStore;
/// use fundamental_authz::tuple::WallTime;
/// use fundamental_sql_memory::MemoryDatabase;
///
/// let store = MemoryTupleStore::new(MemoryDatabase::new());
/// // Caveats with a time window now read 2026-10-01T09:00:00Z as the time.
/// store.set_now(WallTime::from_unix_seconds(1_790_845_200));
/// ```
#[derive(Clone, Debug)]
pub struct MemoryTupleStore {
    db: MemoryDatabase,
    /// The instant a test fixed, shared by every clone; `None` follows the wall clock.
    now: Arc<Mutex<Option<WallTime>>>,
}

impl MemoryTupleStore {
    /// Holds its tuples in `db`, its clock following the wall clock.
    #[must_use]
    pub fn new(db: MemoryDatabase) -> Self {
        Self {
            db,
            now: Arc::new(Mutex::new(None)),
        }
    }

    /// Fixes the clock every later evaluation reads at `now`; called again, it moves it.
    ///
    /// The engine's plausibility bound still applies: an evaluation at an implausible `now`
    /// fails with [`AuthzError::ImplausibleClock`].
    #[instrument(skip(self))]
    pub fn set_now(&self, now: WallTime) {
        *self.clock() = Some(now);
    }

    /// The instant an evaluation opened now reads at.
    fn now(&self) -> WallTime {
        self.clock().unwrap_or_else(WallTime::now)
    }

    /// The fixed instant, held whole even when a test panicked while holding its lock.
    fn clock(&self) -> MutexGuard<'_, Option<WallTime>> {
        self.now.lock().unwrap_or_else(|poisoned| {
            // The guarded value is a plain instant, so a poisoned lock still holds a whole one.
            warn!("the store's clock lock was poisoned; reading the instant it holds");
            poisoned.into_inner()
        })
    }

    /// Runs `work` in a transaction, and again whole while it fails with a retryable error, up
    /// to [`DELETE_RETRIES`] times, as the SQL store's pool does.
    ///
    /// Its own loop, not `Backoff::retry`: an in-process conflict has no server to back off
    /// from, and `AuthzError` does not forward the `is_retryable` that helper asks of an error.
    ///
    /// # Errors
    ///
    /// The error of `work` or of the commit; a retryable one once the retries are spent.
    async fn retried<T>(
        &self,
        work: impl AsyncFnOnce(&mut MemoryTransaction) -> Result<T, AuthzError> + Clone,
    ) -> Result<T, AuthzError> {
        let mut attempt = 1;
        loop {
            match self
                .db
                .transaction(IsolationLevel::Serializable, work.clone())
                .await
            {
                // Asked of the cause: `AuthzError` does not forward `is_retryable`.
                Err(AuthzError::Storage(error))
                    if error.is_retryable() && attempt <= DELETE_RETRIES =>
                {
                    debug!(attempt, %error, "running the transaction again");
                    attempt += 1;
                }
                outcome => return outcome,
            }
        }
    }

    /// A copy of every tuple as it stands now, for one evaluation to read.
    #[instrument(skip(self), fields(tuples))]
    async fn snapshot(&self) -> Result<MemoryDatabase, AuthzError> {
        let rows = self
            .db
            .repository::<RelationTupleRow>()
            .execute(&QueryBuilder::<RelationTupleRow, SqlDb>::new())
            .await?;
        let copy = MemoryDatabase::new();
        let held = copy.repository::<RelationTupleRow>();
        for row in &rows {
            held.upsert(row).await?;
        }
        Span::current().record("tuples", rows.len());
        debug!(tuples = rows.len(), "copied the tuples for one evaluation");
        Ok(copy)
    }

    /// Runs a filtered tuple query on the evaluation's copy.
    #[instrument(skip(scope, builder))]
    async fn query(
        scope: &MemoryReadScope,
        builder: QueryBuilder<RelationTupleRow, SqlDb>,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        let rows = scope
            .tuples()
            .repository::<RelationTupleRow>()
            .execute(&builder)
            .await?;
        tuple_reads::tuples_of(rows)
    }
}

impl TupleStore for MemoryTupleStore {
    fn backend(&self) -> BackendTag {
        BackendTag::Memory
    }

    type Scope = MemoryReadScope;

    /// Runs `body` over a copy of the tuples taken now, at the store's clock.
    ///
    /// One memory database already reflects every write, so every consistency reads the same.
    #[instrument(skip(self, body))]
    async fn evaluate<'a, F, T>(
        &'a self,
        consistency: Consistency,
        body: F,
    ) -> Result<T, AuthzError>
    where
        F: Fn(Arc<Self::Scope>) -> ScopedEval<'a, T> + Send + Sync + 'a,
        T: Send + 'a,
    {
        debug!(
            ?consistency,
            "one memory database reads every consistency alike"
        );
        // Stamped before the copy, so the zookie understates freshness: the safe direction.
        let clock = ClockScope::new(HybridClock::now(), self.now());
        let tuples = self.snapshot().await?;
        body(Arc::new(MemoryReadScope::new(tuples, clock))).await
    }

    #[instrument(skip(self, scope), fields(object = %object, relation = %relation, subject = %subject))]
    async fn read_edge(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        subject: &SubjectRef,
    ) -> Result<Option<DirectEdge>, AuthzError> {
        let tuples = Self::query(scope, tuple_reads::edge_query(object, relation, subject)).await?;
        Ok(tuple_reads::edge_of(tuples))
    }

    #[instrument(skip(self, scope), fields(object = %object, relation = %relation, limit))]
    async fn read_usersets(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Self::query(scope, tuple_reads::usersets_query(object, relation, limit)).await
    }

    #[instrument(skip(self, scope), fields(object = %object, relation = %relation, limit))]
    async fn read_all(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Self::query(scope, tuple_reads::all_query(object, relation, limit)).await
    }

    #[instrument(skip(self, scope), fields(subject = %subject, limit))]
    async fn read_by_subject(
        &self,
        scope: &Self::Scope,
        subject: &SubjectRef,
        object_namespace: Option<&NamespaceName>,
        relation: Option<&RelationName>,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Self::query(
            scope,
            tuple_reads::by_subject_query(subject, object_namespace, relation, limit),
        )
        .await
    }

    /// Upserts each tuple by its identity, so a tuple given twice is held once, as given last.
    #[instrument(skip(self, tuples), fields(tuples = tuples.len()))]
    async fn write(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        let repo = self.db.repository::<RelationTupleRow>();
        for tuple in tuples {
            repo.upsert(&RelationTupleRow::from_tuple(tuple)?).await?;
        }
        Ok(HybridClock::now())
    }

    /// Deletes each tuple by its identity in one transaction, so no evaluation sees half a
    /// revocation; one already gone is not an error.
    ///
    /// A delete refused because tuples were written meanwhile is run again, three times at
    /// most; then the retryable error is returned.
    #[instrument(skip(self, tuples), fields(tuples = tuples.len(), removed))]
    async fn delete(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        let removed = self
            .retried(async |tx| delete_tuples(tx, tuples).await)
            .await?;
        Span::current().record("removed", removed);
        debug!(removed, "deleted the tuples by identity");
        Ok(HybridClock::now())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::tuple::CanonicalId;

    fn owner(user: &str) -> RelationTuple {
        let namespace = |name| NamespaceName::new(name).expect("a valid namespace");
        let id = |value: &str| CanonicalId::new(value).expect("a valid id");
        RelationTuple::new(
            ObjectRef::new(namespace("document"), id("readme")),
            RelationName::new("owner").expect("a valid relation"),
            SubjectRef::leaf(namespace("user"), id(user)),
        )
    }

    /// Deletes `owner("bob")` while another writer gets in before each of the first `conflicts`
    /// commits, returning the outcome, the attempts made and the tuples left.
    async fn delete_beside_writes(conflicts: u32) -> (Result<usize, AuthzError>, u32, Vec<String>) {
        let store = MemoryTupleStore::new(MemoryDatabase::new());
        store.write(&[owner("bob")]).await.expect("grant");
        let attempts = AtomicU32::new(0);

        let removed = store
            .retried(async |tx| {
                let removed = delete_tuples(tx, &[owner("bob")]).await?;
                let attempt = attempts.fetch_add(1, Ordering::Relaxed);
                if attempt < conflicts {
                    store.write(&[owner(&format!("other{attempt}"))]).await?;
                }
                Ok(removed)
            })
            .await;

        let left = store
            .db
            .repository::<RelationTupleRow>()
            .execute(&QueryBuilder::<RelationTupleRow, SqlDb>::new())
            .await
            .expect("read");
        let left = tuple_reads::tuples_of(left).expect("tuples");
        let left = left.iter().map(|tuple| tuple.subject.to_string()).collect();
        (removed, attempts.into_inner(), left)
    }

    #[tokio::test]
    async fn a_delete_refused_by_a_concurrent_write_is_run_again() {
        let (removed, attempts, left) = delete_beside_writes(1).await;

        assert_eq!(removed.expect("deleted on the second attempt"), 1);
        assert_eq!(attempts, 2);
        assert_eq!(left, ["user:other0"]);
    }

    #[tokio::test]
    async fn a_delete_refused_every_time_gives_up_with_the_retryable_error() {
        let (removed, attempts, left) = delete_beside_writes(u32::MAX).await;

        let error = removed.expect_err("every commit is refused");
        assert!(
            matches!(&error, AuthzError::Storage(cause) if cause.is_retryable()),
            "{error}"
        );
        assert_eq!(attempts, DELETE_RETRIES + 1);
        assert!(left.contains(&"user:bob".to_owned()), "{left:?}");
    }
}
