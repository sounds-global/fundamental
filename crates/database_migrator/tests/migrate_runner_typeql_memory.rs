//! End-to-end test of [`MigrateRunner`](fundamental_db_migrator::MigrateRunner)'s TypeDB
//! commands against TypeDB's engine run inside this process.
//!
//! The cases are the ones every backend owes the runner, the same list the pinned container
//! runs in `migrate_runner_typeql`; this binary runs them with no server. With them run the
//! binary's `stale` and `reseal`, over the same engine.

#![cfg(not(target_arch = "wasm32"))]

mod keys_commands;
mod typeql_runner;

use fundamental_typeql::TypeqlPool;
use fundamental_typeql_memory::MemoryTypedb;

/// Runs `case` on an empty memory database of its own, gone when the case ends.
async fn in_memory<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let database = MemoryTypedb::new().expect("a memory database");
    case(database.pool()).await;
}

typeql_runner::runner_cases!(in_memory);
