//! The TypeDB adapter: entities and relations stored and read in TypeQL.
//!
//! A model that derives `Entity` is stored as a TypeDB entity, each field an attribute it
//! owns. A [`TypeqlPool`] is the handle on one database; a [`TypeqlRepository`] stores and
//! reads one entity type by its key, on the pool or inside a [`TypeqlTransaction`].
//!
//! A model that derives `Relation` is stored as a TypeDB relation between the entities whose
//! ids its role fields hold. A [`TypeqlRelationRepository`] stores and reads one relation
//! type, by its key or by its players; a [`TypeqlDefinition`] defines relations and the entities
//! that play their roles together.
//!
//! ```no_run
//! use fundamental_macros::Entity;
//! use fundamental_typeql::{TypeqlConfig, TypeqlError, TypeqlPool};
//!
//! #[derive(Entity, Debug, PartialEq)]
//! struct Person {
//!     #[entity(id)]
//!     id: String,
//!     name: String,
//!     nickname: Option<String>,
//! }
//!
//! # async fn example() -> Result<(), TypeqlError> {
//! let config = TypeqlConfig::new("typedb.internal:1729", "library").with_credentials("app", "…");
//! let pool = TypeqlPool::connect(&config).await?;
//! pool.define::<Person>().await?;
//!
//! let ada = Person { id: "ada".to_owned(), name: "Ada".to_owned(), nickname: None };
//! let people = pool.repository::<Person>();
//! people.insert(&ada).await?;
//! assert_eq!(people.find(&ada.id).await?, Some(ada));
//!
//! // Several writes, all or none, run again if another transaction conflicts.
//! pool.transaction(async |tx| {
//!     let people = tx.repository::<Person>();
//!     people.delete(&"ada".to_owned()).await?;
//!     people.count().await
//! })
//! .await?;
//! # Ok(())
//! # }
//! ```
//!
//! # Typed queries
//!
//! [`TypeqlRepository::query`] starts an [`EntityQuery`]: filters, traversals through the
//! relations an entity plays in, sorting, paging and aggregates, written against the model's
//! fields and checked by the compiler, and lowered to one TypeQL query.
//!
//! # The backend seam
//!
//! Everything above is written against two object-safe traits, [`Backend`] and
//! [`BackendTransaction`]: a [`Query`] (TypeQL text and the values bound to it) goes in, an
//! [`Answer`] (rows or JSON documents) comes out, and the only value type is
//! [`Value`](fundamental_core::model::typeql::Value). [`DriverBackend`] implements them over
//! the official driver and is the one module that names it. Another engine plugs in through
//! [`TypeqlPool::from_backend`].
//!
//! # Values are bound
//!
//! A value never becomes query text. A [`Query`] carries its values beside its text, and the
//! backend sends them as the rows of a `given` stage.
//!
//! # Migrations
//!
//! The models are the schema. [`migration`] collects them into one schema, generates the
//! forward-only TypeQL files that turn the last recorded schema into it, and applies the
//! files a database has not run, each exactly once.
//!
//! # Errors
//!
//! [`TypeqlError`] classifies a server refusal by its stable code: a taken key is
//! [`UniqueViolation`](TypeqlError::UniqueViolation), a conflict with a concurrent commit is
//! [`Conflict`](TypeqlError::Conflict), which [`TypeqlPool::transaction`] waits out.
//!
//! The server's own account of a refusal can quote the value it refused, so it is kept in the
//! error's `detail` field and nowhere else: not in the message a user reads, not in the
//! developer message, and in no log event above `trace`.
//!
//! # Operations
//!
//! [`TypeqlConnections`] holds one pool per named connection and routes a model to the pool
//! of its `DOMAIN`; a pool on a leased credential is reconnected under every handle when the
//! lease rotates. A pool records what is done through it to a
//! [`DatabaseMetrics`](fundamental_db::DatabaseMetrics) collector ([`PrometheusMetrics`],
//! [`TypeqlMetrics`]), logs a query slower than
//! [`slow_query_threshold`](TypeqlConfig::slow_query_threshold) with its TypeQL text and never
//! its bound values, and runs each query and each begin, commit and rollback in a span
//! ([`create_query_span`], [`create_transaction_span`]). All of it sits above the backend
//! seam, so every engine is observed the same way.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![warn(rustdoc::all)]

mod answer;
mod backend;
mod backend_transaction;
mod begin_options;
mod concept;
mod config;
mod conflict_retry;
mod connections;
mod definition;
mod driver_backend;
mod entity_ops;
mod error;
mod metrics;
pub mod migration;
mod otel;
mod pool;
mod prometheus_metrics;
mod query;
mod query_builder;
mod query_operation;
mod relation_ops;
mod relation_players;
mod relation_repository;
mod repository;
mod result;
mod row;
mod snapshot;
mod telemetry;
// `debug_assertions` too: a fixture's defaults never reach a release build.
#[cfg(all(feature = "test-support", debug_assertions))]
pub mod test_support;
mod transaction;
mod transaction_kind;
mod typeql_tls;

pub use answer::Answer;
pub use backend::Backend;
pub use backend_transaction::BackendTransaction;
pub use begin_options::BeginOptions;
pub use concept::Concept;
pub use config::TypeqlConfig;
pub use conflict_retry::ConflictRetry;
pub use connections::TypeqlConnections;
pub use definition::TypeqlDefinition;
pub use driver_backend::DriverBackend;
pub use error::TypeqlError;
pub use metrics::TypeqlMetrics;
pub use otel::{create_query_span, create_transaction_span, record_outcome};
pub use pool::TypeqlPool;
pub use prometheus_metrics::PrometheusMetrics;
pub use query::Query;
pub use query_builder::{Aggregate, EntityQuery, Grouped, GroupedAggregate, Join, Selection};
pub use relation_players::RelationPlayers;
pub use relation_repository::TypeqlRelationRepository;
pub use repository::TypeqlRepository;
pub use result::TypeqlResult;
pub use row::Row;
pub use snapshot::Snapshot;
pub use transaction::TypeqlTransaction;
pub use transaction_kind::TransactionKind;
pub use typeql_tls::TypeqlTls;
