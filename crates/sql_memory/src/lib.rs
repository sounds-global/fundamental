//! The SQL repositories held in memory: a model's rows written, read and queried as
//! YugabyteDB does, for an app's tests in milliseconds.
//!
//! A [`MemoryDatabase`] begins a [`MemoryTransaction`] as a pool begins a SQL transaction, through
//! `Transactional<SqlDb>`, and the transaction's rows are written through the same
//! `RepositoryTransaction` and `KeyedRepositoryTransaction`. A memory transaction is serial: one
//! runs at a time and a second one begun meanwhile waits, every isolation level is accepted, and
//! no retry or lock wait is simulated. Its writes are seen inside it, published at once by its
//! commit, and discarded by a rollback or when it is dropped uncommitted. A commit whose rows were
//! also written outside it meanwhile fails and publishes nothing.
//!
//! Not supported: `SqlModelQuery`, `update_where`, `Secret` columns, `read_by` row security and
//! savepoints. Each is refused with a typed error, never skipped.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod cells;
mod compare;
mod kinds;
mod matching;
mod memory_database;
mod memory_repository;
mod memory_transaction;
mod reading;
mod unique;
mod writing;

pub use memory_database::MemoryDatabase;
pub use memory_repository::{Held, MemoryRepository};
pub use memory_transaction::MemoryTransaction;
