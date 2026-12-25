//! A model is stored in, and read back from, a real TypeDB server through the official driver.
//!
//! The cases are the ones every backend owes a repository; this binary runs them on a
//! database of its own in the pinned container.

mod operations;
mod support;

use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::{DriverBackend, TypeqlPool};
use tracing_test::traced_test;

/// Runs `case` on an empty database of its own, deleted when the case ends.
async fn on_typedb<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    case(database.pool().clone()).await;
}

support::entity_cases!(on_typedb);

#[traced_test]
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_a_pool_logs_no_warning_and_no_refusal() {
    on_typedb(support::every_read_of_a_pool_ends_without_a_refusal).await;

    logs_assert(support::no_read_was_refused);
}

/// The cases of a relation repository, in a module of their own beside the entity's.
mod a_relation_is_stored_in_typedb {
    use super::on_typedb;

    crate::support::relations::relation_cases!(on_typedb);
}

/// The cases of models that inherit, in a module of their own.
mod a_hierarchy_is_stored_in_typedb {
    use super::on_typedb;

    crate::support::inheritance::inheritance_cases!(on_typedb);
}

/// The cases of hand-written TypeQL: `typeql!` queries, typed answers and functions.
mod a_query_is_written_by_hand_in_typedb {
    use super::on_typedb;

    crate::support::raw::raw_cases!(on_typedb);
}

/// The cases of the limits a transaction is opened with, in a module of their own.
mod a_transaction_is_limited_in_typedb {
    use super::on_typedb;

    crate::support::timeouts::timeout_cases!(on_typedb);
}

/// The cases of models that are deleted by marking them, in a module of their own.
mod a_model_is_soft_deleted_in_typedb {
    use super::on_typedb;

    crate::support::soft_delete::soft_delete_cases!(on_typedb);
}

/// The cases of models with encrypted fields, in a module of their own.
mod a_model_is_encrypted_in_typedb {
    use super::on_typedb;

    crate::support::encryption::encryption_cases!(on_typedb);
}

/// The cases of resealing encrypted fields under the current keys, in a module of their own.
mod a_secret_is_resealed_in_typedb {
    use super::on_typedb;

    crate::support::reseal::reseal_cases!(on_typedb);
}

/// The cases of a field converted between plain text and ciphertext where it is stored.
mod a_field_is_converted_in_place_in_typedb {
    use super::on_typedb;

    crate::support::in_place::in_place_cases!(on_typedb);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_test_database_is_deleted_when_its_fixture_drops() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let name = database.name().to_owned();
    let admin = DriverBackend::connect(database.config())
        .await
        .expect("connected");
    let names = admin.database_names().await.expect("listed");
    assert!(names.contains(&name), "{name} among {names:?}");

    drop(database);

    let names = admin.database_names().await.expect("listed");
    assert!(!names.contains(&name), "{name} among {names:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_that_does_not_exist_is_refused_at_connect() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");

    let refused = TypeqlPool::connect(&server.config("t_never_created"))
        .await
        .expect_err("no such database");

    assert_eq!(
        fundamental_core::Error::error_code(&refused),
        "TYPEQL_015",
        "{refused:?}"
    );
}
