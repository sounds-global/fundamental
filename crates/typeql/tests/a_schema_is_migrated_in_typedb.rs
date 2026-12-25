//! The models are the schema: migrations generated from them are applied to a real TypeDB
//! server, on databases with data in them.
//!
//! The cases are the ones every backend owes the migrations; this binary runs them on a
//! database of its own in the pinned container.

mod migrations;

use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::TypeqlPool;

/// A test database of its own, deleted when it drops.
async fn database() -> TypeqlDatabase {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    TypeqlDatabase::mint(server).await.expect("a test database")
}

/// Runs `case` on an empty database of its own, deleted when the case ends.
async fn on_typedb<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let database = database().await;
    case(database.pool().clone()).await;
}

/// Runs `case` with two connections of their own to one empty database.
async fn on_typedb_twice<C: AsyncFnOnce(TypeqlPool, TypeqlPool)>(case: C) {
    let database = database().await;
    let other = TypeqlPool::connect(database.config())
        .await
        .expect("a second connection");
    case(database.pool().clone(), other).await;
}

migrations::migration_cases!(on_typedb, on_typedb_twice);
