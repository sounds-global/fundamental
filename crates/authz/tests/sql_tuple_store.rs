//! What only the SQL-wire relation-tuple store does: its snapshot, writes and deletes inside a
//! caller's transaction, the cluster's clock, and a read that fails in storage. The store cases it
//! shares with the memory store run in `sql_tuple_store_cases`. They need Docker.
#![cfg(feature = "sql")]
#![allow(missing_docs)]
#![expect(
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]

mod support;
mod tuple_write_cases;

use std::collections::BTreeMap;
use std::sync::Arc;

use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{Authorizer, NativeEngine};
use fundamental_authz::backend::SqlTupleStore;
use fundamental_authz::schema::{
    CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, NamespaceIr, NamespaceName,
    RelatedType, RelationIr, RelationName, SchemaIr,
};
use fundamental_authz::tuple::{
    CanonicalId, Caveat, CaveatContext, DirectEdge, ObjectRef, RelationTuple, SubjectRef,
    TupleStore,
};
use fundamental_authz::zookie::Consistency;
use fundamental_core::Error as _;
use fundamental_db::IsolationLevel;
use fundamental_sql::{ClusterTime, SqlPool};
use fundamental_test_containers::sql::SqlSchema;

/// A fresh store on its own database; bind the returned [`SqlSchema`] for the whole test.
async fn fresh_store() -> (SqlTupleStore, SqlSchema) {
    let (store, _pool, schema) = fresh_store_and_pool().await;
    (store, schema)
}

async fn fresh_store_and_pool() -> (SqlTupleStore, SqlPool, SqlSchema) {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let pool = schema.pool().clone();
    let store = SqlTupleStore::new(pool.clone());
    support::migrate_tuple_table(&pool).await;
    (store, pool, schema)
}

fn ns(name: &str) -> NamespaceName {
    NamespaceName::new(name).expect("valid namespace")
}
fn id(value: &str) -> CanonicalId {
    CanonicalId::new(value).expect("valid id")
}
fn rel(name: &str) -> RelationName {
    RelationName::new(name).expect("valid relation")
}
fn object(namespace: &str, ident: &str) -> ObjectRef {
    ObjectRef::new(ns(namespace), id(ident))
}

#[tokio::test]
async fn strong_snapshot_reads_in_one_snapshot() {
    // A FullConsistency evaluation reads in one `REPEATABLE READ` snapshot.
    let (store, _database) = fresh_store().await;
    let tuple = RelationTuple::new(
        object("document", "spec"),
        rel("owner"),
        SubjectRef::leaf(ns("user"), id("frank")),
    );
    store
        .write(std::slice::from_ref(&tuple))
        .await
        .expect("write");

    store
        .evaluate(Consistency::FullConsistency, |strong| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                let found = store
                    .read_edge(&strong, &tuple.object, &tuple.relation, &tuple.subject)
                    .await
                    .expect("read_edge in the snapshot");
                assert_eq!(
                    found,
                    Some(DirectEdge::Unconditional),
                    "a strong snapshot read finds the committed edge"
                );
                Ok(())
            })
        })
        .await
        .expect("evaluate");
}

/// The store's own read failing is a storage error, never an absence that reads as a denial.
///
/// The tuple table is dropped under a granted tuple, so the read itself fails on the server.
#[tokio::test]
async fn a_read_that_fails_in_storage_is_an_error_not_an_absence() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let granted = RelationTuple::new(
        object("document", "x"),
        rel("viewer"),
        SubjectRef::leaf(ns("user"), id("bob")),
    );
    store
        .write(std::slice::from_ref(&granted))
        .await
        .expect("granted");
    pool.execute_ddl("DROP TABLE authz_relation_tuple")
        .await
        .expect("the tuple table drops");

    let outcome = store
        .evaluate(Consistency::default(), |snap| {
            let store = &store;
            let granted = &granted;
            Box::pin(async move {
                store
                    .read_edge(&snap, &granted.object, &granted.relation, &granted.subject)
                    .await
            })
        })
        .await;

    let Err(AuthzError::Storage(cause)) = &outcome else {
        panic!("a failed read is the store's error, never an absence: {outcome:?}");
    };
    let error = outcome.as_ref().expect_err("failed");
    assert_eq!(
        error.error_code(),
        cause.error_code(),
        "forwarded with its own code"
    );
    assert_eq!(
        error.http_status_code(),
        cause.http_status_code(),
        "forwarded with its own status"
    );
    assert!(
        error.http_status_code() >= 500,
        "a storage failure is the server's: {error:?}"
    );
}

// ── Transactional writes: a resource and its authorization are one commit ───────

/// The function the memory database runs, over a pool: the same outcomes.
#[tokio::test]
async fn a_row_and_its_tuple_are_one_commit_on_a_pool_as_in_memory() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    pool.execute_ddl(
        "CREATE TABLE tuple_write_documents (id uuid PRIMARY KEY, title text NOT NULL)",
    )
    .await
    .expect("the documents table");
    let authz = tuple_write_cases::authorizer(store);

    tuple_write_cases::a_row_and_its_tuple_commit_together(&pool, &authz).await;
    tuple_write_cases::an_error_leaves_neither_the_row_nor_the_tuple(&pool, &authz).await;
    tuple_write_cases::a_revocation_takes_effect_only_once_committed(&pool, &authz).await;
}

/// A resource row and its tuple are written in one transaction.
#[tokio::test]
async fn a_tuple_written_in_a_transaction_is_visible_once_it_commits() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let tuple = RelationTuple::new(
        object("credential", "committed"),
        rel("issuer"),
        SubjectRef::leaf(ns("issuer"), id("acme")),
    );

    pool.transaction(IsolationLevel::Serializable, async |tx| {
        SqlTupleStore::write_in(tx, std::slice::from_ref(&tuple)).await?;
        Ok::<_, AuthzError>(())
    })
    .await
    .expect("commits");

    store
        .evaluate(Consistency::FullConsistency, |snap| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                assert_eq!(
                    store
                        .read_edge(&snap, &tuple.object, &tuple.relation, &tuple.subject)
                        .await
                        .expect("read_edge"),
                    Some(DirectEdge::Unconditional),
                );
                Ok(())
            })
        })
        .await
        .expect("evaluate");
}

/// If the caller's work fails, the authorization it would have granted is gone with it.
#[tokio::test]
async fn a_tuple_written_in_a_transaction_disappears_when_it_rolls_back() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let tuple = RelationTuple::new(
        object("credential", "rolled-back"),
        rel("issuer"),
        SubjectRef::leaf(ns("issuer"), id("acme")),
    );

    let outcome: Result<(), AuthzError> = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            SqlTupleStore::write_in(tx, std::slice::from_ref(&tuple)).await?;
            Err(AuthzError::SchemaSetup("the caller's work failed".into()))
        })
        .await;
    assert!(outcome.is_err(), "the closure's error propagates");

    store
        .evaluate(Consistency::FullConsistency, |snap| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                assert_eq!(
                    store
                        .read_edge(&snap, &tuple.object, &tuple.relation, &tuple.subject)
                        .await
                        .expect("read_edge"),
                    None,
                    "a rolled-back transaction must not leave the grant behind"
                );
                Ok(())
            })
        })
        .await
        .expect("evaluate");
}

/// `write_in` shares `write`'s tuple key, so the same identity twice is one row.
#[tokio::test]
async fn a_transactional_write_is_idempotent_on_the_tuple_identity() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let tuple = RelationTuple::new(
        object("credential", "twice"),
        rel("issuer"),
        SubjectRef::leaf(ns("issuer"), id("acme")),
    );

    store
        .write(std::slice::from_ref(&tuple))
        .await
        .expect("pool write");
    pool.transaction(IsolationLevel::Serializable, async |tx| {
        SqlTupleStore::write_in(tx, std::slice::from_ref(&tuple)).await?;
        Ok::<_, AuthzError>(())
    })
    .await
    .expect("commits");

    store
        .evaluate(Consistency::FullConsistency, |snap| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                let all = store
                    .read_all(&snap, &tuple.object, &tuple.relation, 100)
                    .await
                    .expect("read_all");
                assert_eq!(all.len(), 1, "one identity is one row: {all:?}");
                Ok(())
            })
        })
        .await
        .expect("evaluate");
}

// ── Transactional deletes: a resource and its authorization end together ────────

/// A row's removal and its tuples' revocation commit together.
#[tokio::test]
async fn a_tuple_deleted_in_a_transaction_is_gone_once_it_commits() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let tuple = RelationTuple::new(
        object("membership", "erased"),
        rel("owner"),
        SubjectRef::leaf(ns("member"), id("m-1")),
    );
    store
        .write(std::slice::from_ref(&tuple))
        .await
        .expect("granted");

    let removed = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            SqlTupleStore::delete_in(tx, std::slice::from_ref(&tuple)).await
        })
        .await
        .expect("commits");
    assert_eq!(removed, 1, "the grant was not the row that was removed");

    store
        .evaluate(Consistency::FullConsistency, |snap| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                assert_eq!(
                    store
                        .read_edge(&snap, &tuple.object, &tuple.relation, &tuple.subject)
                        .await?,
                    None,
                    "the authority survived the transaction that revoked it"
                );
                Ok::<_, AuthzError>(())
            })
        })
        .await
        .expect("reads");
}

/// A rolled-back revocation leaves the authority intact.
#[tokio::test]
async fn a_revocation_rolled_back_leaves_the_authority_standing() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let tuple = RelationTuple::new(
        object("membership", "kept"),
        rel("owner"),
        SubjectRef::leaf(ns("member"), id("m-2")),
    );
    store
        .write(std::slice::from_ref(&tuple))
        .await
        .expect("granted");

    let rolled_back = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            SqlTupleStore::delete_in(tx, std::slice::from_ref(&tuple)).await?;
            Err::<(), AuthzError>(AuthzError::UndefinedNamespace {
                namespace: "the row deletion failed".to_owned(),
            })
        })
        .await;
    assert!(rolled_back.is_err(), "the transaction did not roll back");

    store
        .evaluate(Consistency::FullConsistency, |snap| {
            let store = &store;
            let tuple = &tuple;
            Box::pin(async move {
                assert!(
                    store
                        .read_edge(&snap, &tuple.object, &tuple.relation, &tuple.subject)
                        .await?
                        .is_some(),
                    "a rolled-back revocation still took the authority away"
                );
                Ok::<_, AuthzError>(())
            })
        })
        .await
        .expect("reads");
}

/// Revoking what is already revoked removes nothing and is not an error.
#[tokio::test]
async fn revoking_an_absent_tuple_removes_nothing_and_does_not_fail() {
    let (_store, pool, _database) = fresh_store_and_pool().await;
    let never_granted = RelationTuple::new(
        object("membership", "absent"),
        rel("owner"),
        SubjectRef::leaf(ns("member"), id("m-3")),
    );

    let removed = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            SqlTupleStore::delete_in(tx, std::slice::from_ref(&never_granted)).await
        })
        .await
        .expect("commits");
    assert_eq!(removed, 0);
}

fn windowed_schema() -> Arc<SchemaIr> {
    let now = || CaveatOperand::Param("now".into());
    let document = NamespaceIr::new(
        ns("document"),
        vec![RelationIr::direct(
            rel("owner"),
            vec![RelatedType::leaf(ns("user"))],
        )],
    )
    .with_caveats(BTreeMap::from([(
        CaveatName::new("on_duty").expect("valid"),
        CaveatIr::And(vec![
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
        ]),
    )]));
    Arc::new(
        SchemaIr::builder()
            .namespace_ir(NamespaceIr::new(ns("user"), vec![]))
            .namespace_ir(document)
            .build()
            .expect("valid schema"),
    )
}

/// A caveat's `now` is the cluster's clock as read by the evaluation, the zookie's instant.
#[tokio::test]
async fn now_is_the_databases_time() {
    let (store, pool, _database) = fresh_store_and_pool().await;
    let authz = NativeEngine::new(store, windowed_schema());
    let second = |wall_nanos: u64| i64::try_from(wall_nanos / 1_000_000_000).expect("fits");

    let opened = second(ClusterTime::read(&pool).await.expect("clock").nanos());
    let tuple = RelationTuple::new(
        object("document", "rota"),
        rel("owner"),
        SubjectRef::leaf(ns("user"), id("olga")),
    )
    .with_caveat(Caveat::new(
        CaveatName::new("on_duty").expect("valid"),
        CaveatContext::new()
            .with("from", CaveatValue::Timestamp(opened + 1))
            .with("until", CaveatValue::Timestamp(opened + 2)),
    ));
    Authorizer::write(&authz, &[tuple]).await.expect("write");

    let (mut admitted, mut refused) = (0, 0);
    loop {
        let response = Authorizer::check(
            &authz,
            object("document", "rota"),
            rel("owner"),
            SubjectRef::leaf(ns("user"), id("olga")),
            CaveatContext::new(),
            Consistency::FullConsistency,
        )
        .await
        .expect("check");
        let observed = second(response.evaluated_at.ts().wall);
        assert_eq!(
            response.allowed,
            observed == opened + 1,
            "the decision and the zookie must name one instant (zookie second {observed})"
        );
        if response.allowed {
            admitted += 1;
        } else {
            refused += 1;
        }
        if observed > opened + 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        admitted > 0 && refused > 0,
        "{admitted} admitted, {refused} refused"
    );
}
