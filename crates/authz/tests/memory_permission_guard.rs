//! The `authorize(...)` guard end to end over the memory tuple store: the pattern an app copies
//! for its own permission tests, with no container, no offline crate and no SQLite.
#![cfg(all(
    feature = "server",
    feature = "sql-memory",
    not(target_arch = "wasm32")
))]
#![allow(missing_docs, reason = "test binary")]

use std::collections::BTreeMap;
use std::slice;
use std::sync::Arc;

use fundamental_auth::{AuthenticatedPrincipal, UserId};
use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{DynAuthorizer, HasAuthorizer, NativeEngine};
use fundamental_authz::backend::{MemoryReadScope, MemoryTupleStore};
use fundamental_authz::middleware::{Authorized, authorize};
use fundamental_authz::schema::{
    CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, Namespace, NamespaceExt,
    NamespaceName, RelationName, SchemaIr,
};
use fundamental_authz::tuple::{
    Caveat, CaveatContext, DirectEdge, ObjectRef, RelationTuple, ScopedEval, SubjectRef,
    TupleStore, WallTime,
};
use fundamental_authz::zookie::{BackendTag, Consistency, HybridTs};
use fundamental_core::AnyError;
use fundamental_db::DatabaseError;
use fundamental_macros::Namespace;
use fundamental_server::{HttpContext, PathParams, Route};
use fundamental_sql_memory::MemoryDatabase;

#[derive(Namespace)]
enum User {}

#[derive(Namespace)]
enum Document {
    #[relation(direct(User))]
    Owner,
    #[relation(union(Owner, direct(User)))]
    Viewer,
}

#[derive(Namespace)]
enum Team {
    #[relation(direct(User))]
    Operator,
}

/// 2026-10-01T09:00:00Z.
const SHIFT_FROM: u64 = 1_790_845_200;
const SHIFT_UNTIL: u64 = SHIFT_FROM + 8 * 3600;

#[derive(Clone)]
struct AppState {
    authz: Arc<dyn DynAuthorizer>,
}

impl HasAuthorizer for AppState {
    fn authorizer(&self) -> &dyn DynAuthorizer {
        self.authz.as_ref()
    }
}

/// user / document / team, with an `on_duty` window caveat on `team`.
fn schema() -> Arc<SchemaIr> {
    let now = || CaveatOperand::Param("now".into());
    let on_duty = CaveatIr::And(vec![
        CaveatIr::Compare {
            left: now(),
            op: CompareOp::Gte,
            right: CaveatOperand::Param("from".into()),
        },
        CaveatIr::Compare {
            left: now(),
            op: CompareOp::Lt,
            right: CaveatOperand::Param("until".into()),
        },
    ]);
    Arc::new(
        SchemaIr::builder()
            .namespace::<User>()
            .namespace::<Document>()
            .namespace_ir(Team::ir().with_caveats(BTreeMap::from([(
                CaveatName::new("on_duty").expect("a valid caveat name"),
                on_duty,
            )])))
            .build()
            .expect("valid schema"),
    )
}

fn user(id: &str) -> SubjectRef {
    User::subject(id).expect("a valid subject")
}

fn everyone() -> SubjectRef {
    SubjectRef::wildcard(NamespaceName::new("user").expect("a valid namespace"))
}

fn document(id: &str, relation: &str, subject: SubjectRef) -> RelationTuple {
    RelationTuple::new(
        Document::object(id).expect("a valid object"),
        RelationName::new(relation).expect("a valid relation"),
        subject,
    )
}

/// A state whose authorizer is the real engine over `store`, granted `tuples` through it.
async fn state_over<S: TupleStore + 'static>(store: S, tuples: &[RelationTuple]) -> AppState {
    let authz: Arc<dyn DynAuthorizer> = Arc::new(NativeEngine::new(store, schema()));
    authz.write(tuples).await.expect("grant");
    AppState { authz }
}

async fn state_with(tuples: &[RelationTuple]) -> AppState {
    state_over(MemoryTupleStore::new(MemoryDatabase::new()), tuples).await
}

fn principal(user: &str) -> AuthenticatedPrincipal {
    AuthenticatedPrincipal {
        user_id: UserId::new(user),
        device_id: None,
        scopes: Vec::new(),
        expires_at: 0,
    }
}

fn request(state: AppState, id: &str, user: Option<&str>) -> HttpContext<AppState> {
    let ctx = HttpContext::new(state, "req-1")
        .with_params(PathParams::from_iter([("id".to_string(), id.to_string())]));
    match user {
        Some(user) => ctx.with_principal(Some(principal(user))),
        None => ctx,
    }
}

/// `GET /documents/{id}` guarded by `relation`; the handler answers the id the guard authorized.
fn documents_route(relation: Document) -> Route<AppState> {
    Route::get(
        "/documents/{id}",
        |ctx: HttpContext<AppState>, _input: ()| async move {
            Ok::<_, AnyError>(Authorized::<Document>::from_context(&ctx).map(|a| a.id().to_owned()))
        },
    )
    .middleware(authorize(relation))
}

async fn view(state: AppState, id: &str, user: Option<&str>) -> Result<Vec<u8>, AnyError> {
    documents_route(Document::Viewer)
        .dispatch(request(state, id, user), Vec::new())
        .await
}

fn assert_refused(err: &AnyError, status: u16) {
    assert_eq!(err.get().http_status_code(), status, "{err:?}");
    if status == 403 {
        assert_eq!(err.get().error_code(), "AUTHZ_014", "{err:?}");
    }
}

#[tokio::test]
async fn a_holder_reaches_the_handler_with_the_object_the_guard_authorized() {
    let state = state_with(&[document("readme", "viewer", user("alice"))]).await;
    let body = view(state, "readme", Some("alice"))
        .await
        .expect("alice may view readme");
    assert_eq!(body, b"\"readme\"");
}

#[tokio::test]
async fn a_principal_without_the_relation_is_refused_with_the_guards_code() {
    let state = state_with(&[document("readme", "viewer", user("alice"))]).await;
    let err = view(state, "readme", Some("mallory"))
        .await
        .expect_err("mallory holds nothing on readme");
    assert_refused(&err, 403);
}

#[tokio::test]
async fn a_request_with_no_principal_is_refused_as_unauthenticated() {
    let state = state_with(&[document("readme", "viewer", user("alice"))]).await;
    let err = view(state, "readme", None)
        .await
        .expect_err("no principal, no public grant");
    assert_refused(&err, 401);
}

#[tokio::test]
async fn a_public_wildcard_grant_admits_a_request_with_no_principal() {
    let state = state_with(&[document("readme", "viewer", everyone())]).await;
    let body = view(state, "readme", None)
        .await
        .expect("a public document needs no principal");
    assert_eq!(body, b"\"readme\"");
}

#[tokio::test]
async fn a_relation_on_another_document_does_not_admit_this_one() {
    let state = state_with(&[
        document("secrets", "viewer", user("mallory")),
        document("roadmap", "viewer", everyone()),
    ])
    .await;
    let err = view(state.clone(), "readme", Some("mallory"))
        .await
        .expect_err("mallory views secrets, not readme");
    assert_refused(&err, 403);
    let err = view(state, "readme", None)
        .await
        .expect_err("roadmap is public, readme is not");
    assert_refused(&err, 401);
}

#[tokio::test]
async fn an_owner_is_a_viewer_through_the_union_and_a_viewer_is_no_owner() {
    let state = state_with(&[
        document("readme", "owner", user("alice")),
        document("readme", "viewer", user("bob")),
    ])
    .await;
    view(state.clone(), "readme", Some("alice"))
        .await
        .expect("the owner relation admits a viewer route");

    let err = documents_route(Document::Owner)
        .dispatch(request(state, "readme", Some("bob")), Vec::new())
        .await
        .expect_err("viewing does not make bob an owner");
    assert_refused(&err, 403);
}

#[tokio::test]
async fn a_revoked_relation_refuses_the_next_request() {
    let grant = document("readme", "owner", user("alice"));
    let state = state_with(slice::from_ref(&grant)).await;
    view(state.clone(), "readme", Some("alice"))
        .await
        .expect("alice owns readme");

    state
        .authz
        .delete(slice::from_ref(&grant))
        .await
        .expect("revoke");
    let err = view(state, "readme", Some("alice"))
        .await
        .expect_err("alice was revoked");
    assert_refused(&err, 403);
}

/// `team:night#operator@user:olga`, for the shift only.
fn on_shift() -> RelationTuple {
    RelationTuple::new(
        Team::object("night").expect("a valid object"),
        RelationName::new("operator").expect("a valid relation"),
        user("olga"),
    )
    .with_caveat(Caveat::new(
        CaveatName::new("on_duty").expect("a valid caveat name"),
        CaveatContext::new()
            .with("from", CaveatValue::Timestamp(SHIFT_FROM.cast_signed()))
            .with("until", CaveatValue::Timestamp(SHIFT_UNTIL.cast_signed())),
    ))
}

#[tokio::test]
async fn a_time_window_admits_inside_it_and_refuses_outside_it() {
    let store = MemoryTupleStore::new(MemoryDatabase::new());
    let state = state_over(store.clone(), &[on_shift()]).await;
    let route = Route::get("/teams/{id}", |_ctx, _input: ()| async move {
        Ok::<_, AnyError>(())
    })
    .middleware(authorize(Team::Operator));

    let at = WallTime::from_unix_seconds;
    let just_before = |secs: u64| WallTime::from_unix_nanos(at(secs).unix_nanos() - 1);
    for (now, admits) in [
        (just_before(SHIFT_FROM), false),
        (at(SHIFT_FROM), true),
        (just_before(SHIFT_UNTIL), true),
        (at(SHIFT_UNTIL), false),
    ] {
        store.set_now(now);
        let answer = route
            .dispatch(request(state.clone(), "night", Some("olga")), Vec::new())
            .await;
        match (answer, admits) {
            (Ok(_), true) => {}
            (Err(err), false) => assert_refused(&err, 403),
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

fn lost() -> AuthzError {
    DatabaseError::query("the tuple store is unreachable").into()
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
            AnyError::from(lost()).get().error_code(),
            "{who:?}: the guard answers the store's own error"
        );
    }
}
