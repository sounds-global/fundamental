//! Tuples written and deleted inside a memory transaction.
#![cfg(feature = "sql-memory")]
#![allow(missing_docs, reason = "test binary")]

mod tuple_write_cases;

use std::slice;
use std::sync::Arc;

use fundamental_authz::authorizer::DynAuthorizer;
use fundamental_authz::backend::{MemoryTupleStore, write_tuples};
use fundamental_db::{IsolationLevel, Transaction as _, Transactional as _};
use fundamental_sql_memory::MemoryDatabase;
use tuple_write_cases::{Document, authorizer, grants, owned};
use uuid::Uuid;

/// A memory database and the authorizer whose tuples live in it.
fn fresh() -> (MemoryDatabase, Arc<dyn DynAuthorizer>) {
    let database = MemoryDatabase::new();
    let authz = authorizer(MemoryTupleStore::new(database.clone()));
    (database, authz)
}

#[tokio::test]
async fn a_row_and_its_tuple_commit_together() {
    let (database, authz) = fresh();
    tuple_write_cases::a_row_and_its_tuple_commit_together(&database, &authz).await;
}

#[tokio::test]
async fn an_error_leaves_neither_the_row_nor_the_tuple() {
    let (database, authz) = fresh();
    tuple_write_cases::an_error_leaves_neither_the_row_nor_the_tuple(&database, &authz).await;
}

#[tokio::test]
async fn a_revocation_takes_effect_only_once_committed() {
    let (database, authz) = fresh();
    tuple_write_cases::a_revocation_takes_effect_only_once_committed(&database, &authz).await;
}

#[tokio::test]
async fn a_dropped_or_rolled_back_transaction_grants_nothing() {
    let (database, authz) = fresh();
    let tuple = owned(&Document {
        id: Uuid::new_v4(),
        title: "plan".to_owned(),
    });

    for roll_back in [false, true] {
        let mut tx = database
            .begin(IsolationLevel::Serializable)
            .await
            .expect("begin");
        write_tuples(&mut tx, slice::from_ref(&tuple))
            .await
            .expect("writes");
        if roll_back {
            tx.rollback().await.expect("rollback");
        } else {
            drop(tx);
        }
        assert!(!grants(&authz, &tuple).await, "roll_back: {roll_back}");
    }
}
