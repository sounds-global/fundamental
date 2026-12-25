//! End-to-end test of [`MigrateRunner`](fundamental_db_migrator::MigrateRunner)'s TypeDB
//! commands against a real TypeDB server (Docker).
//!
//! The cases are the ones every backend owes the runner; this binary runs them on a database
//! of its own in the pinned container.

#![cfg(not(target_arch = "wasm32"))]

mod typeql_runner;

use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::TypeqlPool;

/// Runs `case` on an empty database of its own, deleted when the case ends.
async fn on_typedb<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    case(database.pool().clone()).await;
}

typeql_runner::runner_cases!(on_typedb);
