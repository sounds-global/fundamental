//! A row and the relation tuple that mirrors it, written in one transaction of any
//! [`Repositories`].
//!
//! The cases are written once: the memory test binary runs them over a memory database, the SQL
//! tuple-store binary over a pool. Each asks the authorizer what the writes granted.

use std::fmt::Debug;
use std::slice;
use std::sync::Arc;

use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{DynAuthorizer, NativeEngine};
use fundamental_authz::backend::{delete_tuples, write_tuples};
use fundamental_authz::schema::{
    NamespaceIr, NamespaceName, RelatedType, RelationIr, RelationName, SchemaIr,
};
use fundamental_authz::tuple::{
    CanonicalId, CaveatContext, ObjectRef, RelationTuple, SubjectRef, TupleStore,
};
use fundamental_authz::zookie::Consistency;
use fundamental_db::{
    IsolationLevel, KeyedRepositoryTransaction as _, QueryExecutor as _, Repository as _,
    RepositoryTransaction as _,
};
use fundamental_sql::{Repositories, RepositoriesTransaction as _};
use uuid::Uuid;

/// The app's row the tuple mirrors.
#[derive(Clone, Debug, fundamental_macros::Model)]
#[model(sql, table = "tuple_write_documents")]
pub(crate) struct Document {
    #[model(id)]
    pub id: Uuid,
    pub title: String,
}

/// The reason of the error the domain functions force.
const FORCED: &str = "the caller's work failed";

/// Where the forced error of [`share`] strikes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fail {
    Never,
    BetweenTheWrites,
    AfterTheWrites,
}

fn rel(name: &str) -> RelationName {
    RelationName::new(name).expect("valid relation")
}

fn ns(name: &str) -> NamespaceName {
    NamespaceName::new(name).expect("valid namespace")
}

/// The authorizer the cases ask, over `store`.
pub(crate) fn authorizer<S: TupleStore + 'static>(store: S) -> Arc<dyn DynAuthorizer> {
    let schema = SchemaIr::builder()
        .namespace_ir(NamespaceIr::new(ns("user"), vec![]))
        .namespace_ir(NamespaceIr::new(
            ns("document"),
            vec![RelationIr::direct(
                rel("owner"),
                vec![RelatedType::leaf(ns("user"))],
            )],
        ))
        .build()
        .expect("valid schema");
    Arc::new(NativeEngine::new(store, Arc::new(schema)))
}

pub(crate) fn document() -> Document {
    Document {
        id: Uuid::new_v4(),
        title: "plan".to_owned(),
    }
}

fn object_of(document: &Document) -> ObjectRef {
    ObjectRef::new(
        ns("document"),
        CanonicalId::new(document.id.to_string()).expect("valid id"),
    )
}

/// The tuple that makes `alice` the owner of `document`.
pub(crate) fn owned(document: &Document) -> RelationTuple {
    let alice = SubjectRef::leaf(ns("user"), CanonicalId::new("alice").expect("valid id"));
    RelationTuple::new(object_of(document), rel("owner"), alice)
}

/// Whether the authorizer grants what `tuple` says, as anyone outside a transaction asks.
pub(crate) async fn grants(authz: &Arc<dyn DynAuthorizer>, tuple: &RelationTuple) -> bool {
    authz
        .check(
            tuple.object.clone(),
            tuple.relation.clone(),
            tuple.subject.clone(),
            CaveatContext::new(),
            Consistency::FullConsistency,
        )
        .await
        .expect("check")
        .allowed
}

fn assert_forced<T: Debug>(outcome: Result<T, AuthzError>, fail: Fail) {
    assert!(
        matches!(&outcome, Err(AuthzError::SchemaSetup(why)) if why == FORCED),
        "{fail:?}: {outcome:?}"
    );
}

async fn held<R: Repositories>(rows: &R, document: &Document) -> bool {
    let documents = rows.repository::<Document>();
    let all = documents
        .execute(&documents.query())
        .await
        .expect("reads the documents");
    all.iter().any(|row| row.id == document.id)
}

/// The domain function: the row and its owner's tuple, both or neither.
async fn share<R: Repositories>(
    rows: &R,
    authz: &Arc<dyn DynAuthorizer>,
    document: &Document,
    fail: Fail,
) -> Result<(), AuthzError> {
    let tuple = owned(document);
    rows.transaction(IsolationLevel::Serializable, async |tx| {
        tx.rows::<Document>().insert(document).await?;
        if fail == Fail::BetweenTheWrites {
            return Err(AuthzError::SchemaSetup(FORCED.into()));
        }
        write_tuples(tx, slice::from_ref(&tuple)).await?;
        assert!(!grants(authz, &tuple).await, "granted before the commit");
        if fail == Fail::AfterTheWrites {
            return Err(AuthzError::SchemaSetup(FORCED.into()));
        }
        Ok(())
    })
    .await
}

/// The reverse domain function, returning how many tuples it removed.
async fn unshare<R: Repositories>(
    rows: &R,
    authz: &Arc<dyn DynAuthorizer>,
    document: &Document,
    fail: Fail,
) -> Result<usize, AuthzError> {
    let tuple = owned(document);
    rows.transaction(IsolationLevel::Serializable, async |tx| {
        tx.keyed_rows::<Document>().delete(&document.id).await?;
        let removed = delete_tuples(tx, slice::from_ref(&tuple)).await?;
        if removed > 0 {
            assert!(grants(authz, &tuple).await, "revoked before the commit");
        }
        if fail == Fail::AfterTheWrites {
            return Err(AuthzError::SchemaSetup(FORCED.into()));
        }
        Ok(removed)
    })
    .await
}

pub(crate) async fn a_row_and_its_tuple_commit_together<R: Repositories>(
    rows: &R,
    authz: &Arc<dyn DynAuthorizer>,
) {
    let document = document();
    share(rows, authz, &document, Fail::Never)
        .await
        .expect("commits");
    assert!(held(rows, &document).await);
    assert!(grants(authz, &owned(&document)).await);
}

pub(crate) async fn an_error_leaves_neither_the_row_nor_the_tuple<R: Repositories>(
    rows: &R,
    authz: &Arc<dyn DynAuthorizer>,
) {
    for fail in [Fail::BetweenTheWrites, Fail::AfterTheWrites] {
        let document = document();
        assert_forced(share(rows, authz, &document, fail).await, fail);
        assert!(!held(rows, &document).await, "{fail:?} left the row");
        assert!(
            !grants(authz, &owned(&document)).await,
            "{fail:?} left the tuple"
        );
    }
}

pub(crate) async fn a_revocation_takes_effect_only_once_committed<R: Repositories>(
    rows: &R,
    authz: &Arc<dyn DynAuthorizer>,
) {
    let document = document();
    share(rows, authz, &document, Fail::Never)
        .await
        .expect("commits");

    let fail = Fail::AfterTheWrites;
    assert_forced(unshare(rows, authz, &document, fail).await, fail);
    assert!(held(rows, &document).await);
    assert!(
        grants(authz, &owned(&document)).await,
        "a rolled-back revocation revoked"
    );

    let removed = unshare(rows, authz, &document, Fail::Never)
        .await
        .expect("commits");
    assert_eq!(removed, 1);
    assert!(!held(rows, &document).await);
    assert!(!grants(authz, &owned(&document)).await);

    let removed = unshare(rows, authz, &document, Fail::Never)
        .await
        .expect("revoking the absent is not an error");
    assert_eq!(removed, 0);
}
