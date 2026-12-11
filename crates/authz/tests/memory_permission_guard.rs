//! The `authorize(...)` guard end to end over the memory tuple store: the pattern an app copies
//! for its own permission tests, with no container, no offline crate and no SQLite.
#![cfg(all(
    feature = "server",
    feature = "sql-memory",
    not(target_arch = "wasm32")
))]
#![allow(missing_docs, reason = "test binary")]

mod guard_cases;

use std::sync::Arc;

use fundamental_authz::AuthzError;
use fundamental_authz::backend::{MemoryReadScope, MemoryTupleStore};
use fundamental_authz::schema::{NamespaceName, RelationName};
use fundamental_authz::tuple::{
    DirectEdge, ObjectRef, RelationTuple, ScopedEval, SubjectRef, TupleStore, WallTime,
};
use fundamental_authz::zookie::{BackendTag, Consistency, HybridTs};
use fundamental_db::DatabaseError;
use fundamental_sql_memory::MemoryDatabase;

use guard_cases::{
    SHIFT_FROM, SHIFT_UNTIL, assert_forbidden, document, on_shift, request, state_over, team_route,
    user, view,
};

/// An empty memory tuple store; it holds its own database, so nothing else must outlive it.
async fn empty_store() -> (MemoryTupleStore, ()) {
    (MemoryTupleStore::new(MemoryDatabase::new()), ())
}

guard_cases::guard_cases!(empty_store);

#[tokio::test]
async fn a_time_window_admits_inside_it_and_refuses_outside_it() {
    let store = MemoryTupleStore::new(MemoryDatabase::new());
    let state = state_over(store.clone(), &[on_shift()]).await;

    let at = WallTime::from_unix_seconds;
    let just_before = |secs: u64| WallTime::from_unix_nanos(at(secs).unix_nanos() - 1);
    for (now, admits) in [
        (just_before(SHIFT_FROM), false),
        (at(SHIFT_FROM), true),
        (just_before(SHIFT_UNTIL), true),
        (at(SHIFT_UNTIL), false),
    ] {
        store.set_now(now);
        let answer = team_route()
            .dispatch(request(state.clone(), "night", Some("olga")), Vec::new())
            .await;
        match (answer, admits) {
            (Ok(_), true) => {}
            (Err(err), false) => assert_forbidden(&err),
            (answer, _) => panic!("at {now:?}, olga admitted: {admits}; got {answer:?}"),
        }
    }
}

// ── A failing store is an error, never a denial and never an allow ──────────────

/// The memory store whose every read fails, as a store that lost its database would.
#[derive(Clone)]
struct FailingStore {
    inner: MemoryTupleStore,
}

/// What a store that lost its database answers: a storage error, `DB_002` with status 500.
fn lost() -> AuthzError {
    AuthzError::Storage(DatabaseError::query("the tuple store is unreachable"))
}

impl TupleStore for FailingStore {
    fn backend(&self) -> BackendTag {
        self.inner.backend()
    }

    type Scope = MemoryReadScope;

    async fn evaluate<'a, F, T>(
        &'a self,
        consistency: Consistency,
        body: F,
    ) -> Result<T, AuthzError>
    where
        F: Fn(Arc<Self::Scope>) -> ScopedEval<'a, T> + Send + Sync + 'a,
        T: Send + 'a,
    {
        self.inner.evaluate(consistency, body).await
    }

    async fn read_edge(
        &self,
        _scope: &Self::Scope,
        _object: &ObjectRef,
        _relation: &RelationName,
        _subject: &SubjectRef,
    ) -> Result<Option<DirectEdge>, AuthzError> {
        Err(lost())
    }

    async fn read_usersets(
        &self,
        _scope: &Self::Scope,
        _object: &ObjectRef,
        _relation: &RelationName,
        _limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Err(lost())
    }

    async fn read_all(
        &self,
        _scope: &Self::Scope,
        _object: &ObjectRef,
        _relation: &RelationName,
        _limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Err(lost())
    }

    async fn read_by_subject(
        &self,
        _scope: &Self::Scope,
        _subject: &SubjectRef,
        _object_namespace: Option<&NamespaceName>,
        _relation: Option<&RelationName>,
        _limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        Err(lost())
    }

    async fn write(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.inner.write(tuples).await
    }

    async fn delete(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.inner.delete(tuples).await
    }
}

#[tokio::test]
async fn a_failing_store_answers_with_its_error_never_a_denial_or_an_allow() {
    let store = FailingStore {
        inner: MemoryTupleStore::new(MemoryDatabase::new()),
    };
    let state = state_over(store, &[document("readme", "viewer", user("alice"))]).await;

    for who in [Some("alice"), Some("mallory"), None] {
        let err = view(state.clone(), "readme", who)
            .await
            .expect_err("a store that cannot read admits nobody");
        assert_eq!(err.get().http_status_code(), 500, "{who:?}: {err:?}");
        assert_eq!(
            err.get().error_code(),
            "DB_002",
            "{who:?}: the guard answers the store's query error"
        );
    }
}
