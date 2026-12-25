//! TypeDB's own engine run inside the test process: an application's TypeDB tests with no
//! server and no container.
//!
//! [`MemoryTypedb`] is one empty database, and [`MemoryTypedb::pool`] is a
//! [`TypeqlPool`](fundamental_typeql::TypeqlPool) on it. Everything written against a pool
//! runs on it unchanged: repositories, relations, typed queries, transactions, migrations and
//! hand-written TypeQL.
//!
//! # In an application's tests
//!
//! Turn the umbrella's `typeql-memory` feature on under `[dev-dependencies]` only, and give
//! every test a database of its own:
//!
//! ```
//! use fundamental_macros::Entity;
//! use fundamental_typeql::{TypeqlError, TypeqlPool};
//! use fundamental_typeql_memory::MemoryTypedb;
//!
//! #[derive(Entity, Debug, PartialEq)]
//! struct Person {
//!     #[entity(id)]
//!     id: String,
//!     name: String,
//! }
//!
//! /// What the application does, written against a pool.
//! async fn rename(pool: &TypeqlPool, id: &str, name: &str) -> Result<(), TypeqlError> {
//!     pool.transaction(async |tx| {
//!         let people = tx.repository::<Person>();
//!         let Some(mut person) = people.find(&id.to_owned()).await? else {
//!             return Ok(());
//!         };
//!         person.name = name.to_owned();
//!         people.update(&person).await
//!     })
//!     .await
//! }
//!
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), TypeqlError> {
//! let pool = MemoryTypedb::new()?.pool();
//! pool.define::<Person>().await?;
//! let people = pool.repository::<Person>();
//! people.insert(&Person { id: "ada".to_owned(), name: "Ada".to_owned() }).await?;
//!
//! rename(&pool, "ada", "Ada Lovelace").await?;
//!
//! let ada = people.find(&"ada".to_owned()).await?;
//! assert_eq!(ada.map(|person| person.name).as_deref(), Some("Ada Lovelace"));
//!
//! // A taken key is refused as the server refuses it.
//! let twin = Person { id: "ada".to_owned(), name: "Twin".to_owned() };
//! let refused = people.insert(&twin).await;
//! assert!(matches!(refused, Err(TypeqlError::UniqueViolation { .. })));
//! # Ok(())
//! # }
//! ```
//!
//! An application that routes its models by domain takes
//! [`MemoryTypedb::connections`], which gives each named connection a database of its own.
//! Code that needs the seam itself takes [`MemoryTypedb::backend`], a [`MemoryBackend`].
//!
//! # What is the same as on a server
//!
//! Nothing here is a reimplementation. The queries are parsed, planned and executed by the
//! engine crates of TypeDB [`ENGINE_VERSION`], the version of the driver and of the server
//! image the container tests start, over RocksDB in a directory that lives in memory where
//! the system has `/dev/shm`. So the same are: every answer, the schema's text, constraints
//! and cardinalities and when they are checked, snapshot isolation, the conflict a second
//! committer meets, the schema lock, and every error code.
//!
//! What a server adds around the engine is its transaction service, and this crate follows it:
//!
//! - a write or a schema query that fails ends the transaction, and every operation after it
//!   is refused with that same failure; a query that does not parse, and a read that fails,
//!   leave it open;
//! - a schema query needs a schema transaction and a write a write transaction, a read
//!   transaction is not committed, and each is refused with the server's code;
//! - a transaction open past its [`timeout`](fundamental_typeql::BeginOptions::timeout) is
//!   ended, and opening one waits for the schema lock no longer than
//!   [`schema_lock_timeout`](fundamental_typeql::BeginOptions::schema_lock_timeout); left
//!   unset they are the server's defaults, five minutes and ten seconds;
//! - an error carries the codes and the text the driver reports, so it is the same
//!   [`TypeqlError`](fundamental_typeql::TypeqlError) variant with the same code.
//!
//! The suites of `fundamental_typeql` and of the migration runner run every case on both
//! backends with the same assertions, and a differential test replays generated sequences of
//! what the framework sends on both and compares every answer and every error code.
//!
//! # What differs
//!
//! - An instance's token ([`Concept::instance`](fundamental_typeql::Concept::instance)) is the
//!   engine's, as on a server, but two databases do not give one instance the same token.
//! - There are no users, no credentials and no TLS, and one database per [`MemoryTypedb`]:
//!   nothing is listed, created or deleted by name.
//! - There is no network, so nothing fails as a connection fails: a
//!   [`Connection`](fundamental_typeql::TypeqlError::Connection) error is only what a closed
//!   connection or an ended transaction answers.
//! - The engine blocks while it works. Every operation runs on Tokio's blocking pool, so
//!   tests need a Tokio runtime, and a query cannot be cancelled once it has started.
//! - A query on which the engine panics is one failed query here, a
//!   [`Server`](fundamental_typeql::TypeqlError::Server) error with no code, where the server
//!   goes down. In 3.15.0 a comparison of two constants (`match 1 == 0;`) is one; a pool
//!   refuses to send it, so only a query handed to a [`MemoryBackend`] directly meets it.
//! - When several of an instance's ownerships break their cardinality at once, the commit
//!   names whichever the engine comes to first (`DVL8` for a key, `DVL10` for another), in an
//!   order that changes from one process to the next, here and on a server. The code the
//!   error is classified by, `CNT5`, is the same.
//! - A test process that is killed leaves its databases' directories behind, in `/dev/shm`
//!   or the temporary directory, under names that start with `fundamental-typeql-memory-`.
//!   On Linux the first database a process opens removes those whose process no longer
//!   exists: a name carries the process id and its namespace, and a directory of a running
//!   process is never touched. Elsewhere nothing is swept, and the system clears its
//!   temporary directory.
//! - A decimal, a duration and a struct cannot be bound to a query or read from a row, as
//!   with the driver's backend: they are refused with
//!   [`UnsupportedValue`](fundamental_typeql::TypeqlError::UnsupportedValue).
//!
//! # Building
//!
//! The engine builds RocksDB from source: a C++ compiler and `libclang` are needed, and a
//! first build takes minutes. After that a database opens in about a hundredth of a second.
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

mod engine;
mod engine_version;
mod memory_backend;
mod memory_typedb;

pub use engine_version::ENGINE_VERSION;
pub use memory_backend::MemoryBackend;
pub use memory_typedb::MemoryTypedb;
