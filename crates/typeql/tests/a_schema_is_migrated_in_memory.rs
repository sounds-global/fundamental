//! The models are the schema: migrations generated from them are applied to TypeDB's engine
//! run inside this process, on databases with data in them.
//!
//! The cases are the ones every backend owes the migrations, the same list the pinned
//! container runs in `a_schema_is_migrated_in_typedb`; this binary runs them with no server.

mod migrations;

use fundamental_typeql::TypeqlPool;
use fundamental_typeql_memory::MemoryTypedb;

/// Runs `case` on an empty memory database of its own, gone when the case ends.
async fn in_memory<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let database = MemoryTypedb::new().expect("a memory database");
    case(database.pool()).await;
}

/// Runs `case` with two connections of their own to one empty memory database.
async fn in_memory_twice<C: AsyncFnOnce(TypeqlPool, TypeqlPool)>(case: C) {
    let database = MemoryTypedb::new().expect("a memory database");
    case(database.pool(), database.pool()).await;
}

migrations::migration_cases!(in_memory, in_memory_twice);
