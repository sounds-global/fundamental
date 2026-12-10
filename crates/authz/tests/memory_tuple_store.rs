//! The in-memory relation-tuple store: the store cases, and the real engine decided over it.
#![cfg(feature = "sql-memory")]
#![allow(missing_docs, reason = "test binary")]

mod store_cases;

use std::sync::Arc;

use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{DynAuthorizer, NativeEngine};
use fundamental_authz::backend::MemoryTupleStore;
use fundamental_authz::schema::{
    CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, NamespaceIr, NamespaceName,
    RelatedType, RelationIr, RelationName, RewriteIr, SchemaIr,
};
use fundamental_authz::tuple::{
    CanonicalId, Caveat, CaveatContext, ObjectRef, RelationTuple, SubjectRef, TupleStore, WallTime,
};
use fundamental_authz::zookie::{BackendTag, Consistency, Zookie};
use fundamental_sql_memory::MemoryDatabase;

async fn fresh() -> MemoryTupleStore {
    MemoryTupleStore::new(MemoryDatabase::new())
}

store_cases::store_cases!(fresh);

fn nn(s: &str) -> NamespaceName {
    NamespaceName::new(s).expect("namespace")
}
fn rn(s: &str) -> RelationName {
    RelationName::new(s).expect("relation")
}
fn id(s: &str) -> CanonicalId {
    CanonicalId::new(s).expect("id")
}
fn obj(ns: &str, ident: &str) -> ObjectRef {
    ObjectRef::new(nn(ns), id(ident))
}
fn user(ident: &str) -> SubjectRef {
    SubjectRef::leaf(nn("user"), id(ident))
}
fn computed(relation: &str) -> RewriteIr {
    RewriteIr::ComputedUserset {
        relation: rn(relation),
    }
}
fn tuple(object: ObjectRef, relation: &str, subject: SubjectRef) -> RelationTuple {
    RelationTuple::new(object, rn(relation), subject)
}

/// document / folder / group / user, with an `on_duty` window caveat on `document`.
fn schema() -> Arc<SchemaIr> {
    let user = NamespaceIr::new(nn("user"), vec![]);
    let group = NamespaceIr::new(
        nn("group"),
        vec![RelationIr::direct(
            rn("member"),
            vec![
                RelatedType::leaf(nn("user")),
                RelatedType::userset(nn("group"), rn("member")),
            ],
        )],
    );
    let folder = NamespaceIr::new(
        nn("folder"),
        vec![RelationIr::direct(
            rn("viewer"),
            vec![RelatedType::leaf(nn("user"))],
        )],
    );
    Arc::new(
        SchemaIr::builder()
            .namespace_ir(user)
            .namespace_ir(group)
            .namespace_ir(folder)
            .namespace_ir(document())
            .build()
            .expect("valid schema"),
    )
}

/// A document's owner, editor, parent folder, banned and viewer, with the `on_duty` caveat.
fn document() -> NamespaceIr {
    NamespaceIr::new(
        nn("document"),
        vec![
            RelationIr::direct(
                rn("owner"),
                vec![
                    RelatedType::leaf(nn("user")),
                    RelatedType::userset(nn("group"), rn("member")),
                ],
            ),
            RelationIr::new(
                rn("editor"),
                RewriteIr::Union(vec![computed("owner"), RewriteIr::This]),
                vec![RelatedType::leaf(nn("user"))],
            ),
            RelationIr::direct(rn("parent"), vec![RelatedType::leaf(nn("folder"))]),
            RelationIr::direct(rn("banned"), vec![RelatedType::leaf(nn("user"))]),
            RelationIr::new(
                rn("viewer"),
                RewriteIr::Exclusion {
                    include: Box::new(RewriteIr::Union(vec![
                        computed("editor"),
                        RewriteIr::TupleToUserset {
                            tupleset: rn("parent"),
                            computed: rn("viewer"),
                        },
                        RewriteIr::This,
                    ])),
                    exclude: Box::new(computed("banned")),
                },
                vec![RelatedType::leaf(nn("user"))],
            ),
        ],
    )
    .with_caveats([(CaveatName::new("on_duty").expect("caveat"), on_duty())].into())
}

/// `now >= from && now < until`.
fn on_duty() -> CaveatIr {
    CaveatIr::And(vec![
        CaveatIr::Compare {
            left: CaveatOperand::Param("now".into()),
            op: CompareOp::Gte,
            right: CaveatOperand::Param("from".into()),
        },
        CaveatIr::Compare {
            left: CaveatOperand::Param("now".into()),
            op: CompareOp::Lt,
            right: CaveatOperand::Param("until".into()),
        },
    ])
}

/// What `fun add authz` writes into an app's `src/authz.rs`, over this test's schema.
fn authorizer<S: TupleStore + 'static>(store: S) -> Arc<dyn DynAuthorizer> {
    Arc::new(NativeEngine::new(store, schema()))
}

/// An authorizer over a fresh memory store, granted `tuples` through the authorizer.
async fn granted(tuples: &[RelationTuple]) -> Arc<dyn DynAuthorizer> {
    let authz = authorizer(fresh().await);
    authz.write(tuples).await.expect("grant");
    authz
}

async fn may(authz: &Arc<dyn DynAuthorizer>, object: ObjectRef, relation: &str, who: &str) -> bool {
    authz
        .check(
            object,
            rn(relation),
            user(who),
            CaveatContext::new(),
            Consistency::default(),
        )
        .await
        .expect("check")
        .allowed
}

#[tokio::test]
async fn a_direct_relation_grants_and_denies() {
    let authz = granted(&[tuple(obj("document", "readme"), "owner", user("bob"))]).await;
    assert!(may(&authz, obj("document", "readme"), "owner", "bob").await);
    assert!(!may(&authz, obj("document", "readme"), "owner", "eve").await);
}

#[tokio::test]
async fn a_computed_userset_folds_owner_into_editor() {
    let authz = granted(&[tuple(obj("document", "readme"), "owner", user("bob"))]).await;
    assert!(may(&authz, obj("document", "readme"), "editor", "bob").await);
}

#[tokio::test]
async fn a_userset_grants_its_members() {
    let authz = granted(&[
        tuple(obj("group", "eng"), "member", user("alice")),
        tuple(
            obj("document", "readme"),
            "owner",
            SubjectRef::userset(nn("group"), id("eng"), rn("member")),
        ),
    ])
    .await;
    assert!(may(&authz, obj("document", "readme"), "owner", "alice").await);
    assert!(!may(&authz, obj("document", "readme"), "owner", "mallory").await);
}

#[tokio::test]
async fn a_tuple_to_userset_walks_the_parent_folder() {
    let authz = granted(&[
        tuple(
            obj("document", "readme"),
            "parent",
            SubjectRef::leaf(nn("folder"), id("root")),
        ),
        tuple(obj("folder", "root"), "viewer", user("dave")),
    ])
    .await;
    assert!(may(&authz, obj("document", "readme"), "viewer", "dave").await);
    assert!(!may(&authz, obj("document", "readme"), "viewer", "erin").await);
}

#[tokio::test]
async fn an_exclusion_removes_the_banned_from_the_viewers() {
    let authz = granted(&[
        tuple(obj("document", "readme"), "editor", user("carol")),
        tuple(obj("document", "readme"), "editor", user("bob")),
        tuple(obj("document", "readme"), "banned", user("carol")),
    ])
    .await;
    assert!(!may(&authz, obj("document", "readme"), "viewer", "carol").await);
    assert!(may(&authz, obj("document", "readme"), "viewer", "bob").await);
}

#[tokio::test]
async fn a_wildcard_grants_every_subject() {
    let authz = granted(&[tuple(
        obj("document", "pub"),
        "viewer",
        SubjectRef::wildcard(nn("user")),
    )])
    .await;
    assert!(may(&authz, obj("document", "pub"), "viewer", "anyone").await);
    assert!(may(&authz, obj("document", "pub"), "viewer", "someone_else").await);
}

#[tokio::test]
async fn a_revoked_tuple_grants_nothing_on_the_next_check() {
    let grant = tuple(obj("document", "readme"), "owner", user("bob"));
    let authz = granted(std::slice::from_ref(&grant)).await;
    assert!(may(&authz, obj("document", "readme"), "viewer", "bob").await);

    authz
        .delete(std::slice::from_ref(&grant))
        .await
        .expect("revoke");
    assert!(!may(&authz, obj("document", "readme"), "owner", "bob").await);
    assert!(!may(&authz, obj("document", "readme"), "viewer", "bob").await);
}

#[tokio::test]
async fn its_zookies_carry_the_memory_tag() {
    let authz = authorizer(fresh().await);
    let written = authz
        .write(&[tuple(obj("document", "readme"), "owner", user("bob"))])
        .await
        .expect("grant");
    let checked = authz
        .check(
            obj("document", "readme"),
            rn("owner"),
            user("bob"),
            CaveatContext::new(),
            Consistency::default(),
        )
        .await
        .expect("check")
        .evaluated_at;

    for zookie in [written, checked] {
        assert_eq!(zookie.backend(), BackendTag::Memory);
        let decoded = Zookie::decode(&zookie.encode()).expect("decode");
        assert_eq!(decoded.backend(), BackendTag::Memory);
        for other in [BackendTag::SqlDb, BackendTag::CqlDb, BackendTag::Offline] {
            assert_ne!(decoded.backend(), other);
        }
    }
}

#[tokio::test]
async fn two_stores_over_one_database_hold_the_same_tuples() {
    let db = MemoryDatabase::new();
    let writer = authorizer(MemoryTupleStore::new(db.clone()));
    let reader = authorizer(MemoryTupleStore::new(db));
    writer
        .write(&[tuple(obj("document", "readme"), "owner", user("bob"))])
        .await
        .expect("grant");
    assert!(may(&reader, obj("document", "readme"), "owner", "bob").await);
}

/// 2026-10-01T09:00:00Z.
const SHIFT_FROM: u64 = 1_790_845_200;
const SHIFT_UNTIL: u64 = SHIFT_FROM + 8 * 3600;

fn on_shift() -> RelationTuple {
    tuple(obj("document", "rota"), "editor", user("erin")).with_caveat(Caveat::new(
        CaveatName::new("on_duty").expect("caveat"),
        CaveatContext::new()
            .with("from", CaveatValue::Timestamp(SHIFT_FROM.cast_signed()))
            .with("until", CaveatValue::Timestamp(SHIFT_UNTIL.cast_signed())),
    ))
}

async fn erin_may_edit(authz: &Arc<dyn DynAuthorizer>) -> Result<bool, AuthzError> {
    authz
        .check(
            obj("document", "rota"),
            rn("editor"),
            user("erin"),
            CaveatContext::new(),
            Consistency::default(),
        )
        .await
        .map(|response| response.allowed)
}

#[tokio::test]
async fn a_window_opens_and_closes_at_the_instant_the_test_sets() {
    let store = fresh().await;
    let authz = authorizer(store.clone());
    authz.write(&[on_shift()]).await.expect("grant");

    let at = WallTime::from_unix_seconds;
    let just_before = |secs: u64| WallTime::from_unix_nanos(at(secs).unix_nanos() - 1);
    let cases = [
        (at(SHIFT_FROM - 1), false),
        (just_before(SHIFT_FROM), false),
        (at(SHIFT_FROM), true),
        (just_before(SHIFT_UNTIL), true),
        (at(SHIFT_UNTIL), false),
    ];
    for (now, admits) in cases {
        store.set_now(now);
        assert_eq!(
            erin_may_edit(&authz).await.expect("check"),
            admits,
            "at {now:?}"
        );
    }
}

#[tokio::test]
async fn an_implausible_clock_is_refused() {
    let store = fresh().await;
    let authz = authorizer(store.clone());
    authz.write(&[on_shift()]).await.expect("grant");

    store.set_now(WallTime::from_unix_nanos(0));
    let refused = erin_may_edit(&authz)
        .await
        .expect_err("an evaluation at the epoch must be refused");
    assert!(
        matches!(refused, AuthzError::ImplausibleClock { .. }),
        "{refused:?}"
    );
}
