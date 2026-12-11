//! The `authorize(...)` guard cases every tuple store must answer alike, run by one test binary
//! per store: `guard_cases!(fresh)` expands to one `#[tokio::test]` per case, each over the empty
//! store `fresh` returns. What only one store can do stays in that store's own binary.

#![allow(
    dead_code,
    reason = "each binary uses the fixtures its own store-specific cases need"
)]

use std::collections::BTreeMap;
use std::slice;
use std::sync::Arc;

use fundamental_auth::{AuthenticatedPrincipal, UserId};
use fundamental_authz::authorizer::{DynAuthorizer, HasAuthorizer, NativeEngine};
use fundamental_authz::middleware::{Authorized, authorize};
use fundamental_authz::schema::{
    CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, Namespace, NamespaceExt,
    NamespaceName, RelationName, SchemaBuilder, SchemaIr,
};
use fundamental_authz::tuple::{Caveat, CaveatContext, RelationTuple, SubjectRef, TupleStore};
use fundamental_core::AnyError;
use fundamental_macros::Namespace;
use fundamental_server::{HttpContext, PathParams, Route};

/// Expands to one `#[tokio::test]` per guard case, each over the store `$fresh().await` returns
/// as `(store, held)`; `held` lives until the case ends.
macro_rules! guard_cases {
    ($fresh:path) => {
        $crate::guard_cases::guard_cases!(@cases $fresh;
            a_holder_reaches_the_handler_with_the_object_the_guard_authorized,
            a_principal_without_the_relation_is_refused_with_the_guards_code,
            a_request_with_no_principal_is_refused_as_unauthenticated,
            a_public_wildcard_grant_admits_a_request_with_no_principal,
            a_public_wildcard_grant_admits_a_named_principal_too,
            a_relation_on_another_document_does_not_admit_this_one,
            a_wildcard_on_another_document_does_not_admit_this_one,
            an_owner_is_a_viewer_through_the_union,
            a_viewer_is_no_owner,
            a_revoked_relation_refuses_the_next_request
        );
    };
    (@cases $fresh:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let (store, _held) = $fresh().await;
                $crate::guard_cases::$case(store).await;
            }
        )*
    };
}
pub(crate) use guard_cases;

#[derive(Namespace)]
pub(crate) enum User {}

#[derive(Namespace)]
pub(crate) enum Document {
    #[relation(direct(User))]
    Owner,
    #[relation(union(Owner, direct(User)))]
    Viewer,
}

#[derive(Namespace)]
pub(crate) enum Team {
    #[relation(direct(User))]
    Operator,
}

/// 2026-10-01T09:00:00Z.
pub(crate) const SHIFT_FROM: u64 = 1_790_845_200;
pub(crate) const SHIFT_UNTIL: u64 = SHIFT_FROM + 8 * 3600;

/// An app state whose only part is its authorizer.
#[derive(Clone)]
pub(crate) struct GuardState {
    pub(crate) authz: Arc<dyn DynAuthorizer>,
}

impl HasAuthorizer for GuardState {
    fn authorizer(&self) -> &dyn DynAuthorizer {
        self.authz.as_ref()
    }
}

/// The schema every guard case runs against.
pub(crate) fn schema() -> Arc<SchemaIr> {
    Arc::new(schema_builder().build().expect("valid schema"))
}

/// user / document / team, with an `on_duty` window caveat on `team`; a binary that needs
/// a namespace of its own adds it here, so the shared namespaces are described once.
pub(crate) fn schema_builder() -> SchemaBuilder {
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
    SchemaIr::builder()
        .namespace::<User>()
        .namespace::<Document>()
        .namespace_ir(Team::ir().with_caveats(BTreeMap::from([(
            CaveatName::new("on_duty").expect("a valid caveat name"),
            on_duty,
        )])))
}

pub(crate) fn user(id: &str) -> SubjectRef {
    User::subject(id).expect("a valid subject")
}

pub(crate) fn everyone() -> SubjectRef {
    SubjectRef::wildcard(NamespaceName::new("user").expect("a valid namespace"))
}

pub(crate) fn document(id: &str, relation: &str, subject: SubjectRef) -> RelationTuple {
    RelationTuple::new(
        Document::object(id).expect("a valid object"),
        RelationName::new(relation).expect("a valid relation"),
        subject,
    )
}

/// `team:night#operator@user:olga`, for the shift only.
pub(crate) fn on_shift() -> RelationTuple {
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

/// A state whose authorizer is the real engine over `store`, granted `tuples` through it.
pub(crate) async fn state_over<S: TupleStore + 'static>(
    store: S,
    tuples: &[RelationTuple],
) -> GuardState {
    let authz: Arc<dyn DynAuthorizer> = Arc::new(NativeEngine::new(store, schema()));
    authz.write(tuples).await.expect("grant");
    GuardState { authz }
}

pub(crate) fn principal(user: &str) -> AuthenticatedPrincipal {
    AuthenticatedPrincipal {
        user_id: UserId::new(user),
        device_id: None,
        scopes: Vec::new(),
        expires_at: 0,
    }
}

/// A request for the object `id`, by `user` or by no principal.
pub(crate) fn request(state: GuardState, id: &str, user: Option<&str>) -> HttpContext<GuardState> {
    let ctx = HttpContext::new(state, "req-1")
        .with_params(PathParams::from_iter([("id".to_string(), id.to_string())]));
    match user {
        Some(user) => ctx.with_principal(Some(principal(user))),
        None => ctx,
    }
}

/// `GET /documents/{id}` guarded by `relation`; the handler answers the id the guard authorized.
pub(crate) fn documents_route(relation: Document) -> Route<GuardState> {
    Route::get(
        "/documents/{id}",
        |ctx: HttpContext<GuardState>, _input: ()| async move {
            Ok::<_, AnyError>(Authorized::<Document>::from_context(&ctx).map(|a| a.id().to_owned()))
        },
    )
    .middleware(authorize(relation))
}

/// `GET /teams/{id}` guarded by `operator`.
pub(crate) fn team_route() -> Route<GuardState> {
    Route::get("/teams/{id}", |_ctx, _input: ()| async move {
        Ok::<_, AnyError>(())
    })
    .middleware(authorize(Team::Operator))
}

pub(crate) async fn view(
    state: GuardState,
    id: &str,
    user: Option<&str>,
) -> Result<Vec<u8>, AnyError> {
    documents_route(Document::Viewer)
        .dispatch(request(state, id, user), Vec::new())
        .await
}

/// The guard's refusal of a principal that does not hold the relation.
pub(crate) fn assert_forbidden(err: &AnyError) {
    assert_eq!(err.get().http_status_code(), 403, "{err:?}");
    assert_eq!(err.get().error_code(), "AUTHZ_014", "{err:?}");
}

/// The guard's refusal of a request with no principal, where nothing is public.
pub(crate) fn assert_unauthenticated(err: &AnyError) {
    assert_eq!(err.get().http_status_code(), 401, "{err:?}");
    assert_eq!(err.get().error_code(), "API_009", "{err:?}");
}

pub(crate) async fn a_holder_reaches_the_handler_with_the_object_the_guard_authorized<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("readme", "viewer", user("alice"))]).await;
    let body = view(state, "readme", Some("alice"))
        .await
        .expect("alice may view readme");
    assert_eq!(body, b"\"readme\"");
}

pub(crate) async fn a_principal_without_the_relation_is_refused_with_the_guards_code<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("readme", "viewer", user("alice"))]).await;
    let err = view(state, "readme", Some("mallory"))
        .await
        .expect_err("mallory holds nothing on readme");
    assert_forbidden(&err);
}

pub(crate) async fn a_request_with_no_principal_is_refused_as_unauthenticated<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("readme", "viewer", user("alice"))]).await;
    let err = view(state, "readme", None)
        .await
        .expect_err("no principal, no public grant");
    assert_unauthenticated(&err);
}

pub(crate) async fn a_public_wildcard_grant_admits_a_request_with_no_principal<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("readme", "viewer", everyone())]).await;
    let body = view(state, "readme", None)
        .await
        .expect("a public document needs no principal");
    assert_eq!(body, b"\"readme\"");
}

/// The wildcard admits every subject of the namespace, named or not.
pub(crate) async fn a_public_wildcard_grant_admits_a_named_principal_too<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("readme", "viewer", everyone())]).await;
    let body = view(state, "readme", Some("nobody-in-particular"))
        .await
        .expect("the wildcard covers every user");
    assert_eq!(body, b"\"readme\"");
}

pub(crate) async fn a_relation_on_another_document_does_not_admit_this_one<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("secrets", "viewer", user("mallory"))]).await;
    let err = view(state, "readme", Some("mallory"))
        .await
        .expect_err("mallory views secrets, not readme");
    assert_forbidden(&err);
}

/// A wildcard on one document must not leak to another.
pub(crate) async fn a_wildcard_on_another_document_does_not_admit_this_one<
    S: TupleStore + 'static,
>(
    store: S,
) {
    let state = state_over(store, &[document("roadmap", "viewer", everyone())]).await;
    let err = view(state, "readme", None)
        .await
        .expect_err("roadmap is public, readme is not");
    assert_unauthenticated(&err);
}

pub(crate) async fn an_owner_is_a_viewer_through_the_union<S: TupleStore + 'static>(store: S) {
    let state = state_over(store, &[document("readme", "owner", user("alice"))]).await;
    let body = view(state, "readme", Some("alice"))
        .await
        .expect("the owner relation admits a viewer route");
    assert_eq!(body, b"\"readme\"");
}

pub(crate) async fn a_viewer_is_no_owner<S: TupleStore + 'static>(store: S) {
    let state = state_over(store, &[document("readme", "viewer", user("bob"))]).await;
    let err = documents_route(Document::Owner)
        .dispatch(request(state, "readme", Some("bob")), Vec::new())
        .await
        .expect_err("viewing does not make bob an owner");
    assert_forbidden(&err);
}

pub(crate) async fn a_revoked_relation_refuses_the_next_request<S: TupleStore + 'static>(store: S) {
    let grant = document("readme", "viewer", user("alice"));
    let state = state_over(store, slice::from_ref(&grant)).await;
    view(state.clone(), "readme", Some("alice"))
        .await
        .expect("alice views readme");

    state
        .authz
        .delete(slice::from_ref(&grant))
        .await
        .expect("revoke");
    let err = view(state, "readme", Some("alice"))
        .await
        .expect_err("alice was revoked");
    assert_forbidden(&err);
}
