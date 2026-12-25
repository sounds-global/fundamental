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
//! The [`guide`] walks through all of it, from a first model to a migrated, observed
//! database, with a worked example (`examples/people_and_companies`).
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
//! # Hand-written TypeQL
//!
//! What the builder cannot say is written as TypeQL, and stays checked. [`typeql!`] holds a
//! query to TypeDB's grammar while the crate compiles, takes every label from the models
//! (`{Person}`, `{Person::name}`, `{Employment::employee}`) and binds every value (`{name}`).
//! [`TypeqlPool::query`] and [`TypeqlTransaction::query`] run it, in a read transaction or a
//! write one as its stages need, and read the answer into types:
//!
//! - [`rows`](PendingQuery::rows) into a [`#[derive(TypeqlRow)]`](derive@TypeqlRow) struct,
//!   each field the variable of its name: a value, a whole entity or relation, or an `Option`
//!   of either for a variable a `try` may leave unbound. A field the query does not select
//!   does not compile. The derive implements the [`TypeqlRow`](trait@TypeqlRow) trait of the
//!   same name;
//! - [`tuples`](PendingQuery::tuples) into tuples, in the order the query selects;
//! - [`documents`](PendingQuery::documents) into any `serde::Deserialize` type, for a nested
//!   `fetch`. A document that does not fit names the path that failed.
//!
//! ```no_run
//! use fundamental_macros::{Entity, Relation};
//! use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlRow, typeql};
//!
//! #[derive(Entity, Debug, PartialEq)]
//! #[entity(plays(Employment::employee))]
//! struct Person {
//!     #[entity(id)]
//!     id: String,
//!     name: String,
//!     age: Option<i64>,
//! }
//!
//! #[derive(Relation, Debug, PartialEq)]
//! struct Employment {
//!     #[relation(role(Person))]
//!     employee: String,
//!     since: i64,
//! }
//!
//! #[derive(TypeqlRow)]
//! struct Employed {
//!     p: Person,
//!     since: i64,
//!     age: Option<i64>,
//! }
//!
//! # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
//! let from = 1840_i64;
//! let query = typeql! {
//!     match
//!         $p isa {Person};
//!         $e isa {Employment}, links ({Employment::employee}: $p), has {Employment::since} $since;
//!         $since >= {from};
//!         try { $p has {Person::age} $age; };
//!     select $p, $since, $age;
//! };
//! let employed: Vec<Employed> = pool.query(&query).rows().await?;
//! # let _ = employed;
//! # Ok(())
//! # }
//! ```
//!
//! # Functions
//!
//! A TypeDB function is a Rust signature with a TypeQL body, declared with
//! [`#[typeql::function]`](macro@function). Its name is then three things: the function a
//! schema registers ([`TypeqlSchema::function`](migration::TypeqlSchema::function), which
//! migrations define, redefine and undefine), an `async fn` that calls it with its arguments
//! bound, and `{name}` inside [`typeql!`].
//!
//! ```no_run
//! use fundamental_macros::{Entity, Relation};
//! use fundamental_typeql::{Stream, TypeqlError, TypeqlPool, function, typeql};
//!
//! #[derive(Entity, Debug, PartialEq)]
//! #[entity(plays(Follows::follower, Follows::followed))]
//! struct Person {
//!     #[entity(id)]
//!     id: String,
//! }
//!
//! #[derive(Relation, Debug, PartialEq)]
//! struct Follows {
//!     #[relation(role(Person))]
//!     follower: String,
//!     #[relation(role(Person))]
//!     followed: String,
//! }
//!
//! /// Everyone `from` follows, and everyone they follow, and so on.
//! #[function]
//! fn reachable(from: &Person) -> Stream<Person> {
//!     typeql! {
//!         match
//!             { $f isa {Follows}, links ({Follows::follower}: $from, {Follows::followed}: $x); }
//!             or {
//!                 let $mid in {reachable}($from);
//!                 $f isa {Follows}, links ({Follows::follower}: $mid, {Follows::followed}: $x);
//!             };
//!         return { $x };
//!     }
//! }
//!
//! # async fn example(pool: &TypeqlPool, ada: &Person) -> Result<(), TypeqlError> {
//! let found: Vec<Person> = reachable(pool, ada).await?;
//! # let _ = found;
//! # Ok(())
//! # }
//! ```
//!
//! # Soft delete
//!
//! A model declared `#[entity(soft_delete)]` or `#[relation(soft_delete)]` is deleted by
//! marking it: `soft_delete` sets its `<label>-deleted-at` attribute to the moment of the call
//! and `restore` takes it away. Every read of a repository or a typed query leaves the deleted
//! out, and with them the relations a deleted entity plays in; `with_deleted()` and
//! `only_deleted()`, on a repository or on a typed query, read them. `delete` stays a removal.
//! Hand-written TypeQL is sent as written and matches the deleted too, unless it asks: in
//! [`typeql!`], `{Type::alive($v)}` is the statements a typed query hides the deleted by, and
//! `{Type::deleted($v)}` the one `only_deleted()` asks with. See
//! [`TypeqlRepository`], [`TypeqlRelationRepository`] and
//! [the guide](guide::repositories#soft-delete).
//!
//! # Encrypted fields
//!
//! A field whose type is a secret (`SecretString` or `SecretBytes`, bare or in an `Option`) is
//! stored as ciphertext: one `string` attribute that holds the framework's envelope, sealed
//! under the key `#[entity(encrypted = "…")]` names, or `"default"`. With the `encryption`
//! feature a pool takes the key manager, with `TypeqlPool::with_key_manager`; a model with an
//! encrypted field is refused with [`TypeqlError::NoKeyManager`] where it is first written or
//! read through a pool without one.
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use fundamental_core::secrets::SecretString;
//! use fundamental_encryption::KeyManager;
//! use fundamental_macros::Entity;
//! use fundamental_typeql::{TypeqlConfig, TypeqlPool};
//!
//! #[derive(Entity)]
//! struct Patient {
//!     #[entity(id)]
//!     id: String,
//!     #[entity(encrypted = "pii")]
//!     diagnosis: SecretString,
//!     insurance_number: Option<SecretString>,
//! }
//!
//! # async fn example(pii: [u8; 32], default: [u8; 32]) -> Result<(), Box<dyn std::error::Error>> {
//! let keys = KeyManager::builder()
//!     .with_local_key("pii", &pii)
//!     .with_local_key("default", &default)
//!     .build()?;
//! let config = TypeqlConfig::new("typedb.internal:1729", "clinic").with_credentials("app", "…");
//! let pool = TypeqlPool::connect(&config).await?.with_key_manager(Arc::new(keys));
//!
//! let patients = pool.repository::<Patient>();
//! // Uninsured patients: whether a value is there is all a query can ask of an encrypted field.
//! let uninsured = patients.query().filter(|p| p.insurance_number.is_none()).all().await?;
//! # let _ = uninsured;
//! # Ok(())
//! # }
//! ```
//!
//! The ciphertext is authenticated with the label of the type that declares the field, the
//! label of its attribute type and the instance's key, so a value copied onto another
//! instance, or under another attribute, does not open: [`TypeqlError::Sealed`]. Neither label
//! can therefore be renamed: `was` on an encrypted field, or on a type that has one, does not
//! compile, and [`TypeqlSchema::renamed`](migration::TypeqlSchema::renamed) refuses those
//! labels. A relation with an encrypted field has a `#[relation(id)]`. Each write seals anew,
//! so equal secrets are stored as different values: an encrypted field cannot be an id,
//! `unique` or constrained, and its handle has no comparison, search or sort key, which the
//! compiler refuses with the reason. Keys rotate by version, as in the key manager: a value is
//! opened with the key and the version it was sealed under, and written back under the
//! current one. A repository's `stale` counts the instances that hold a value under another
//! key or version than its field's current one, and its `reseal` rewrites them in batches,
//! so that an old key can be retired: see
//! [the guide](guide::operations#retiring-a-key-stale-and-reseal). Hand-written TypeQL opens
//! a model it reads whole, as a repository does, and answers the stored envelope for an
//! attribute it selects by itself.
//!
//! The attribute type of an encrypted field carries a marker, a `@regex` only an envelope
//! matches, so the schema tells it from a plain `string`: TypeDB refuses plain text written
//! there, and a stored field that becomes encrypted, or plain again, under the label it has
//! is refused when its migration is generated
//! ([`TypeqlMigrationError::Resealed`](migration::TypeqlMigrationError::Resealed)), since
//! what is stored would not be what the model reads. It is converted in place instead,
//! through a transition the field declares (`#[entity(sealing)]` on the `SecretString` it is
//! becoming, `#[entity(unsealing)]` on the `String`): the model then reads plain text and
//! envelopes alike and writes the new form, a repository's `seal_stored` or `open_stored`
//! converts what is stored, in batches and beside traffic, and the migration that ends the
//! transition is refused while a value was not converted
//! ([`StillPlain`](migration::TypeqlMigrationError::StillPlain),
//! [`StillSealed`](migration::TypeqlMigrationError::StillSealed)). Or the values move through
//! a new field: see [the migrations guide](guide::migrations#making-a-stored-field-encrypted).
//! See [the guide](guide::modelling#encrypted-fields).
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
//! # Tests without a server
//!
//! `fundamental_typeql_memory` (the umbrella's `typeql-memory` feature, for
//! `[dev-dependencies]`) is such an engine: TypeDB's own, of the pinned server's version, run
//! inside the test process. `MemoryTypedb::new()?.pool()` is a [`TypeqlPool`] on an empty
//! database of its own, and everything on this page runs on it as on a server, error codes
//! and conflicts included. The suites of this crate run every case on both.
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
//!
//! # TLS
//!
//! The driver's gRPC stack compiles ring into rustls beside the aws-lc-rs the rest of the
//! framework is built on, and with two providers rustls picks neither by itself. Opening a
//! connection makes aws-lc-rs the provider of the process ([`install_tls_provider`]), and so
//! does an app that starts serving; a binary that speaks TLS before either calls it first.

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
#[cfg(feature = "encryption")]
mod convert_ops;
mod definition;
mod deleted;
mod driver_backend;
mod entity_ops;
mod error;
mod function;
pub mod guide;
mod install_tls_provider;
mod metrics;
pub mod migration;
mod otel;
mod pool;
mod prometheus_metrics;
mod query;
mod query_builder;
mod query_operation;
mod raw;
mod relation_ops;
mod relation_players;
mod relation_repository;
mod repository;
#[cfg(feature = "encryption")]
mod reseal_ops;
mod result;
#[cfg(feature = "encryption")]
mod rewrite_ops;
mod role_stubs;
mod row;
mod sealer;
mod snapshot;
mod telemetry;
mod transaction_end;
// `debug_assertions` too: a fixture's defaults never reach a release build.
#[cfg(all(feature = "test-support", debug_assertions))]
pub mod test_support;
mod transaction;
mod transaction_kind;
mod typeql_tls;
mod unconnected_backend;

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
pub use function::{
    FunctionArg, FunctionCall, FunctionType, Stream, TypeqlFunction, function_definition,
};
pub use fundamental_macros::{TypeqlRow, typeql, typeql_function as function};
pub use install_tls_provider::install_tls_provider;
pub use metrics::TypeqlMetrics;
pub use otel::{create_query_span, create_transaction_span, record_outcome};
pub use pool::TypeqlPool;
pub use prometheus_metrics::PrometheusMetrics;
pub use query::Query;
pub use query_builder::{Aggregate, EntityQuery, Grouped, GroupedAggregate, Join, Selection};
pub use raw::{
    AsQuery, BindValue, Column, HandleLabel, Labelled, PendingQuery, QueryExecutor, QueryPart,
    RowOf, RowReader, Selects, TypedQuery, TypeqlRow, TypeqlTuple, Unchecked, variable_hash,
};
pub use relation_players::RelationPlayers;
pub use relation_repository::TypeqlRelationRepository;
pub use repository::TypeqlRepository;
pub use result::TypeqlResult;
pub use row::Row;
pub use snapshot::Snapshot;
pub use transaction::TypeqlTransaction;
pub use transaction_kind::TransactionKind;
pub use typeql_tls::TypeqlTls;
