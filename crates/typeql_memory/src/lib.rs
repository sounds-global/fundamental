//! TypeDB's own engine run inside the test process: every TypeQL query answered as the server
//! answers it, with no server and no container.
//!
//! [`MemoryTypedb`] is one empty database. [`MemoryTypedb::begin`] opens a
//! [`MemoryTransaction`] on it, and [`MemoryTransaction::query`] runs any TypeQL the engine
//! runs: schema queries, functions and recursion, `reduce`, `fetch`, `or`, `not` and `try`. A
//! query answers [`Answer::Rows`] of [`Concept`]s or [`Answer::Documents`] of JSON, and a
//! failure is a [`MemoryError`] carrying the engine's own code, such as `CNT9`.
//!
//! Nothing here is a reimplementation: the queries are parsed, planned and executed by the
//! engine crates of TypeDB [`ENGINE_VERSION`], over RocksDB in a directory that lives in memory
//! where the system has `/dev/shm`. What this crate adds is what a server adds around the
//! engine, and it follows the server's gRPC service in it:
//!
//! - a write or a schema query that fails closes the transaction; a query that does not parse,
//!   and a read that fails, leave it open;
//! - a commit ends the transaction, a rollback leaves it open;
//! - a row's columns are sorted by variable name, and an instance comes with its type's label;
//! - a document is the JSON the Rust driver's `ConceptDocument::into_json` gives.
//!
//! # Not supported
//!
//! A decimal, a duration and a struct cannot be given to a query or read from a row, since
//! [`Value`](fundamental_core::model::typeql::Value) has no variant for them: they are refused
//! with [`MemoryError::UnsupportedValue`]. In a document a decimal and a duration are the
//! strings the driver writes; a struct is refused. A datetime-tz in a named zone is read back
//! with its offset and without the zone's name. There are no users, no databases by name, no
//! query options and no transaction timeout.
//!
//! # Building
//!
//! The engine builds RocksDB from source: a C++ compiler and `libclang` are needed, and a
//! first build takes minutes.
//!
//! # Licence of the engine
//!
//! This crate is Apache-2.0. The engine it links is not: the TypeDB crates (`database`,
//! `query`, `executor`, `storage` and the crates they pull in) and the `typeql` parser are
//! licensed by their authors under the Mozilla Public License 2.0. They are used unmodified,
//! fetched by Cargo as git dependencies from the tags
//! [`typedb` 3.15.0](https://github.com/typedb/typedb/tree/3.15.0) and
//! [`typeql` 3.15.0](https://github.com/typedb/typeql/tree/3.15.0), where their source and
//! their licence are. This crate is for tests, and is not published.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod engine_version;
mod memory;

pub use engine_version::ENGINE_VERSION;
pub use memory::{
    Answer, Concept, MemoryError, MemoryTransaction, MemoryTypedb, Row, TransactionKind,
};
