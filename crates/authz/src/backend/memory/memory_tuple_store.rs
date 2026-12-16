//! [`MemoryTupleStore`]: the relation-tuple store held in a memory database, for an app's tests.

use std::sync::{Arc, Mutex, MutexGuard};

use fundamental_core::model::SqlDb;
use fundamental_db::{
    IsolationLevel, QueryBuilder, QueryExecutor, Repository, Transaction, Transactional,
};
use fundamental_sql_memory::MemoryDatabase;
use tracing::{Span, debug, instrument, warn};

use super::memory_read_scope::MemoryReadScope;
use crate::backend::sql::{RelationTupleRow, delete_tuples, tuple_reads};
use crate::error::AuthzError;
use crate::schema::{NamespaceName, RelationName};
use crate::tuple::{
    ClockScope, DirectEdge, ObjectRef, RelationTuple, ScopedEval, SubjectRef, TupleStore, WallTime,
};
use crate::zookie::{BackendTag, Consistency, HybridClock, HybridTs};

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
    #[instrument(skip(self, tuples), fields(tuples = tuples.len(), removed))]
    async fn delete(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        // A commit refused because the tuples were written meanwhile is run again, as the SQL
        // store's pool does.
        let removed = loop {
            let mut tx = self.db.begin(IsolationLevel::Serializable).await?;
            let removed = delete_tuples(&mut tx, tuples).await?;
            match tx.commit().await {
                Err(error) if error.is_retryable() => debug!(%error, "deleting again"),
                committed => {
                    committed?;
                    break removed;
                }
            }
        };
        Span::current().record("removed", removed);
        debug!(removed, "deleted the tuples by identity");
        Ok(HybridClock::now())
    }
}
