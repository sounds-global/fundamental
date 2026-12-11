//! The tuple-store cases every [`TupleStore`] is held to, written once.
//!
//! Each case takes an empty store and asserts what it reads back, never how the store holds its
//! tuples. A test binary runs the whole set against its store with [`store_cases!`], naming an
//! `async fn` that returns an empty store and what must outlive it for the case (a container's
//! test schema, or `()`). Its name builders are the binary's fixtures too.

use std::slice;

use fundamental_authz::AuthzError;
use fundamental_authz::schema::{CaveatName, CaveatValue, NamespaceName, RelationName};
use fundamental_authz::tuple::{
    CanonicalId, Caveat, CaveatContext, DirectEdge, ObjectRef, RelationTuple, SubjectRef,
    TupleStore,
};
use fundamental_authz::zookie::Consistency;
use fundamental_core::Error as _;
use fundamental_db::DatabaseError;

/// One `#[tokio::test]` per store case, each over the empty store `$fresh().await` returns.
///
/// `$fresh` returns `(store, held)`; `held` is kept until the case ends.
macro_rules! store_cases {
    ($fresh:path) => {
        $crate::store_cases::store_cases!(@cases $fresh;
            write_then_point_lookup_finds_exact_edge,
            a_caveated_edge_round_trips_its_caveat,
            a_wildcard_edge_is_a_point_lookup,
            read_usersets_returns_only_userset_edges,
            read_usersets_honours_its_limit,
            read_all_returns_every_edge_of_one_object_relation,
            read_all_honours_its_limit,
            read_by_subject_narrows_by_namespace_and_relation,
            read_by_subject_honours_its_limit,
            a_tuple_written_twice_is_one_tuple_as_given_last,
            a_deleted_tuple_is_gone_and_deleting_it_again_is_not_an_error,
            a_write_during_an_evaluation_is_not_seen_by_it,
            an_error_inside_an_evaluation_comes_back_as_it_was_raised,
        );
    };
    (@cases $fresh:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test]
            async fn $case() {
                let (store, _held) = $fresh().await;
                crate::store_cases::$case(store).await;
            }
        )*
    };
}
pub(crate) use store_cases;

pub(crate) fn ns(name: &str) -> NamespaceName {
    NamespaceName::new(name).expect("valid namespace")
}
pub(crate) fn id(value: &str) -> CanonicalId {
    CanonicalId::new(value).expect("valid id")
}
pub(crate) fn rel(name: &str) -> RelationName {
    RelationName::new(name).expect("valid relation")
}
pub(crate) fn object(namespace: &str, ident: &str) -> ObjectRef {
    ObjectRef::new(ns(namespace), id(ident))
}
pub(crate) fn user(ident: &str) -> SubjectRef {
    SubjectRef::leaf(ns("user"), id(ident))
}
fn eng_members() -> SubjectRef {
    SubjectRef::userset(ns("group"), id("eng"), rel("member"))
}
fn sorted(mut tuples: Vec<RelationTuple>) -> Vec<RelationTuple> {
    tuples.sort_by_key(ToString::to_string);
    tuples
}

/// The edge `tuple` names, read in an evaluation of its own.
async fn edge<S: TupleStore>(store: &S, tuple: &RelationTuple) -> Option<DirectEdge> {
    let tuple = tuple.clone();
    store
        .evaluate(Consistency::default(), move |scope| {
            let tuple = tuple.clone();
            Box::pin(async move {
                store
                    .read_edge(&scope, &tuple.object, &tuple.relation, &tuple.subject)
                    .await
            })
        })
        .await
        .expect("read_edge")
}

async fn usersets<S: TupleStore>(
    store: &S,
    object: &ObjectRef,
    relation: &RelationName,
    limit: usize,
) -> Vec<RelationTuple> {
    let (object, relation) = (object.clone(), relation.clone());
    store
        .evaluate(Consistency::default(), move |scope| {
            let (object, relation) = (object.clone(), relation.clone());
            Box::pin(async move { store.read_usersets(&scope, &object, &relation, limit).await })
        })
        .await
        .expect("read_usersets")
}

async fn all<S: TupleStore>(
    store: &S,
    object: &ObjectRef,
    relation: &RelationName,
    limit: usize,
) -> Vec<RelationTuple> {
    let (object, relation) = (object.clone(), relation.clone());
    store
        .evaluate(Consistency::default(), move |scope| {
            let (object, relation) = (object.clone(), relation.clone());
            Box::pin(async move { store.read_all(&scope, &object, &relation, limit).await })
        })
        .await
        .expect("read_all")
}

async fn by_subject<S: TupleStore>(
    store: &S,
    subject: &SubjectRef,
    object_namespace: Option<NamespaceName>,
    relation: Option<RelationName>,
    limit: usize,
) -> Vec<RelationTuple> {
    let subject = subject.clone();
    store
        .evaluate(Consistency::default(), move |scope| {
            let (subject, object_namespace, relation) =
                (subject.clone(), object_namespace.clone(), relation.clone());
            Box::pin(async move {
                store
                    .read_by_subject(
                        &scope,
                        &subject,
                        object_namespace.as_ref(),
                        relation.as_ref(),
                        limit,
                    )
                    .await
            })
        })
        .await
        .expect("read_by_subject")
}

async fn write<S: TupleStore>(store: &S, tuples: &[RelationTuple]) {
    store.write(tuples).await.expect("write");
}

pub(crate) async fn write_then_point_lookup_finds_exact_edge<S: TupleStore>(store: S) {
    let tuple = RelationTuple::new(object("document", "readme"), rel("viewer"), user("alice"));
    write(&store, slice::from_ref(&tuple)).await;

    assert_eq!(edge(&store, &tuple).await, Some(DirectEdge::Unconditional));
    let bob = RelationTuple::new(tuple.object.clone(), tuple.relation.clone(), user("bob"));
    assert_eq!(edge(&store, &bob).await, None);
    let editor = RelationTuple::new(tuple.object.clone(), rel("editor"), user("alice"));
    assert_eq!(edge(&store, &editor).await, None);
}

pub(crate) async fn a_caveated_edge_round_trips_its_caveat<S: TupleStore>(store: S) {
    let caveat = Caveat::new(
        CaveatName::new("not_expired").expect("valid caveat"),
        CaveatContext::new().with("valid_until", CaveatValue::Timestamp(2000)),
    );
    let tuple = RelationTuple::new(object("document", "budget"), rel("editor"), user("carol"))
        .with_caveat(caveat.clone());
    write(&store, slice::from_ref(&tuple)).await;

    assert_eq!(
        edge(&store, &tuple).await,
        Some(DirectEdge::Conditional(caveat))
    );
}

pub(crate) async fn a_wildcard_edge_is_a_point_lookup<S: TupleStore>(store: S) {
    let public = RelationTuple::new(
        object("document", "pub"),
        rel("viewer"),
        SubjectRef::wildcard(ns("user")),
    );
    write(&store, slice::from_ref(&public)).await;

    assert_eq!(edge(&store, &public).await, Some(DirectEdge::Unconditional));
    let one_user = RelationTuple::new(public.object.clone(), rel("viewer"), user("anyone"));
    assert_eq!(
        edge(&store, &one_user).await,
        None,
        "the wildcard is its own edge; the engine, not the store, widens it"
    );
}

pub(crate) async fn read_usersets_returns_only_userset_edges<S: TupleStore>(store: S) {
    let spec = object("document", "spec");
    let userset = RelationTuple::new(spec.clone(), rel("viewer"), eng_members());
    write(
        &store,
        &[
            RelationTuple::new(spec.clone(), rel("viewer"), user("dave")),
            RelationTuple::new(
                spec.clone(),
                rel("viewer"),
                SubjectRef::wildcard(ns("user")),
            ),
            RelationTuple::new(spec.clone(), rel("editor"), eng_members()),
            userset.clone(),
        ],
    )
    .await;

    assert_eq!(
        usersets(&store, &spec, &rel("viewer"), 100).await,
        vec![userset]
    );
}

pub(crate) async fn read_usersets_honours_its_limit<S: TupleStore>(store: S) {
    let spec = object("document", "spec");
    let groups = ["a", "b", "c"].map(|group| {
        RelationTuple::new(
            spec.clone(),
            rel("viewer"),
            SubjectRef::userset(ns("group"), id(group), rel("member")),
        )
    });
    write(&store, &groups).await;

    assert_eq!(usersets(&store, &spec, &rel("viewer"), 2).await.len(), 2);
    assert_eq!(usersets(&store, &spec, &rel("viewer"), 100).await.len(), 3);
}

pub(crate) async fn read_all_returns_every_edge_of_one_object_relation<S: TupleStore>(store: S) {
    let readme = object("document", "readme");
    let edges = vec![
        RelationTuple::new(
            readme.clone(),
            rel("parent"),
            SubjectRef::leaf(ns("folder"), id("root")),
        ),
        RelationTuple::new(readme.clone(), rel("parent"), eng_members()),
        RelationTuple::new(
            readme.clone(),
            rel("parent"),
            SubjectRef::wildcard(ns("user")),
        ),
    ];
    write(&store, &edges).await;
    write(
        &store,
        &[
            RelationTuple::new(readme.clone(), rel("viewer"), user("erin")),
            RelationTuple::new(
                object("document", "other"),
                rel("parent"),
                SubjectRef::leaf(ns("folder"), id("root")),
            ),
        ],
    )
    .await;

    assert_eq!(
        sorted(all(&store, &readme, &rel("parent"), 100).await),
        sorted(edges)
    );
}

pub(crate) async fn read_all_honours_its_limit<S: TupleStore>(store: S) {
    let readme = object("document", "readme");
    let parents = ["a", "b", "c"].map(|folder| {
        RelationTuple::new(
            readme.clone(),
            rel("parent"),
            SubjectRef::leaf(ns("folder"), id(folder)),
        )
    });
    write(&store, &parents).await;

    assert_eq!(all(&store, &readme, &rel("parent"), 2).await.len(), 2);
    assert_eq!(all(&store, &readme, &rel("parent"), 100).await.len(), 3);
}

pub(crate) async fn read_by_subject_narrows_by_namespace_and_relation<S: TupleStore>(store: S) {
    let alice = user("alice");
    let doc_viewer = RelationTuple::new(object("document", "a"), rel("viewer"), alice.clone());
    let doc_owner = RelationTuple::new(object("document", "b"), rel("owner"), alice.clone());
    let folder_viewer = RelationTuple::new(object("folder", "f"), rel("viewer"), alice.clone());
    write(
        &store,
        &[
            doc_viewer.clone(),
            doc_owner.clone(),
            folder_viewer.clone(),
            RelationTuple::new(object("document", "c"), rel("viewer"), user("bob")),
        ],
    )
    .await;

    assert_eq!(
        sorted(by_subject(&store, &alice, None, None, 100).await),
        sorted(vec![
            doc_viewer.clone(),
            doc_owner.clone(),
            folder_viewer.clone()
        ])
    );
    assert_eq!(
        sorted(by_subject(&store, &alice, Some(ns("document")), None, 100).await),
        sorted(vec![doc_viewer.clone(), doc_owner])
    );
    assert_eq!(
        sorted(by_subject(&store, &alice, None, Some(rel("viewer")), 100).await),
        sorted(vec![doc_viewer.clone(), folder_viewer])
    );
    assert_eq!(
        by_subject(
            &store,
            &alice,
            Some(ns("document")),
            Some(rel("viewer")),
            100
        )
        .await,
        vec![doc_viewer]
    );
}

pub(crate) async fn read_by_subject_honours_its_limit<S: TupleStore>(store: S) {
    let alice = user("alice");
    let docs = ["a", "b", "c"]
        .map(|doc| RelationTuple::new(object("document", doc), rel("viewer"), alice.clone()));
    write(&store, &docs).await;

    assert_eq!(by_subject(&store, &alice, None, None, 2).await.len(), 2);
    assert_eq!(by_subject(&store, &alice, None, None, 100).await.len(), 3);
}

pub(crate) async fn a_tuple_written_twice_is_one_tuple_as_given_last<S: TupleStore>(store: S) {
    let base = RelationTuple::new(object("document", "x"), rel("editor"), user("erin"));
    let hours = base.clone().with_caveat(Caveat::new(
        CaveatName::new("business_hours").expect("valid caveat"),
        CaveatContext::new(),
    ));

    write(&store, &[hours.clone(), base.clone()]).await;
    assert_eq!(edge(&store, &base).await, Some(DirectEdge::Unconditional));

    write(&store, slice::from_ref(&hours)).await;
    assert_eq!(
        edge(&store, &base).await,
        Some(DirectEdge::Conditional(
            hours.caveat.clone().expect("caveat")
        ))
    );
    assert_eq!(
        all(&store, &base.object, &base.relation, 100).await,
        vec![hours],
        "one tuple per identity"
    );
}

pub(crate) async fn a_deleted_tuple_is_gone_and_deleting_it_again_is_not_an_error<S: TupleStore>(
    store: S,
) {
    let kept = RelationTuple::new(object("document", "x"), rel("viewer"), user("bob"));
    let removed = RelationTuple::new(object("document", "x"), rel("viewer"), user("erin"));
    write(&store, &[kept.clone(), removed.clone()]).await;

    store
        .delete(slice::from_ref(&removed))
        .await
        .expect("delete");
    assert_eq!(edge(&store, &removed).await, None);
    assert_eq!(edge(&store, &kept).await, Some(DirectEdge::Unconditional));

    store
        .delete(slice::from_ref(&removed))
        .await
        .expect("deleting a tuple that is gone is not an error");
}

pub(crate) async fn a_write_during_an_evaluation_is_not_seen_by_it<S: TupleStore>(store: S) {
    let late = RelationTuple::new(object("document", "x"), rel("viewer"), user("late"));
    let store = &store;
    let seen = {
        let late = late.clone();
        store
            .evaluate(Consistency::default(), move |scope| {
                let late = late.clone();
                Box::pin(async move {
                    let before = store
                        .read_edge(&scope, &late.object, &late.relation, &late.subject)
                        .await?;
                    store.write(slice::from_ref(&late)).await?;
                    let after = store
                        .read_edge(&scope, &late.object, &late.relation, &late.subject)
                        .await?;
                    Ok((before, after))
                })
            })
            .await
            .expect("evaluate")
    };

    assert_eq!(seen, (None, None), "one evaluation reads one state");
    assert_eq!(
        edge(store, &late).await,
        Some(DirectEdge::Unconditional),
        "the next evaluation sees the write"
    );
}

/// The evaluation's body raises a storage error itself, after a read that succeeds; the store
/// hands that error back as it was, never as an answer.
///
/// The store's own read failing is the SQL binary's case: a memory database's read cannot fail.
pub(crate) async fn an_error_inside_an_evaluation_comes_back_as_it_was_raised<S: TupleStore>(
    store: S,
) {
    let granted = RelationTuple::new(object("document", "x"), rel("viewer"), user("bob"));
    write(&store, slice::from_ref(&granted)).await;
    let store = &store;
    let raised = || AuthzError::Storage(DatabaseError::query("the body's own failure"));

    let outcome = {
        let granted = granted.clone();
        store
            .evaluate(Consistency::default(), move |scope| {
                let granted = granted.clone();
                Box::pin(async move {
                    store
                        .read_edge(&scope, &granted.object, &granted.relation, &granted.subject)
                        .await?;
                    Err::<Option<DirectEdge>, _>(raised())
                })
            })
            .await
    };

    let Err(error @ AuthzError::Storage(_)) = outcome else {
        panic!("the body's error is the outcome, never an answer: {outcome:?}");
    };
    assert_eq!(error.error_code(), raised().error_code());
    assert_eq!(error.http_status_code(), raised().http_status_code());
    assert_eq!(
        edge(store, &granted).await,
        Some(DirectEdge::Unconditional),
        "the failure took nothing away"
    );
}
