//! The SQL repositories held in memory: a model's rows written, read and queried as
//! YugabyteDB does, for an app's tests in milliseconds.
//!
//! [`MemoryDatabase`] opens a [`MemoryTransaction`]: its writes stay its own until it commits, and
//! are gone when it rolls back or is dropped. Every isolation level behaves as `SERIALIZABLE`, and
//! a commit over rows written outside the transaction is refused as a retryable conflict.
//!
//! An outbox model's rows, such as the jobs', are held too: they are sealed under a fixed local
//! key that is never read back. `fundamental_jobs`' `sql-memory` feature schedules jobs through a
//! [`MemoryTransaction`].
//!
//! [`MemoryDatabase::apply_migrations`] keeps a record of applied migrations and the tables they
//! leave, so an app's migration list is tested without an engine.
//!
//! Not supported: `SqlModelQuery`, `update_where`, savepoints, `Secret` columns and `read_by` row
//! security. A transaction refuses `update_where` and `Secret` columns with the same typed errors.
//! It does not implement [`Savepoints`](fundamental_db::Savepoints), so a savepoint on it does not
//! compile.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod cells;
mod compare;
mod kinds;
mod matching;
mod memory_database;
mod memory_ledger;
mod memory_repository;
mod memory_transaction;
mod reading;
mod unique;

pub use memory_database::MemoryDatabase;
pub use memory_repository::{Held, MemoryRepository};
pub use memory_transaction::MemoryTransaction;
