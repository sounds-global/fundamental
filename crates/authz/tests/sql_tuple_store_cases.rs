//! The SQL relation-tuple store held to the store cases the memory store passes; needs Docker.
#![cfg(feature = "sql")]
#![allow(missing_docs, reason = "test binary")]

mod store_cases;
mod support;

use fundamental_authz::backend::SqlTupleStore;
use fundamental_test_containers::sql::SqlSchema;

/// An empty store on a test schema of its own, with the schema kept until the case ends.
async fn empty() -> (SqlTupleStore, SqlSchema) {
    let schema = SqlSchema::mint().await.expect("a test schema");
    support::migrate_tuple_table(schema.pool()).await;
    (SqlTupleStore::new(schema.pool().clone()), schema)
}

store_cases::store_cases!(empty);
