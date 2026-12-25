//! Schema migrations: the model is the schema.
//!
//! The Rust models are the source of truth. A [`TypeqlSchema`] collects them into one
//! [`SchemaModel`]; the generator diffs that against the recorded snapshot of the last
//! migration and writes the next forward-only `.up.tql` file ([`TypeqlMigrations`]); the
//! runner applies the files a database has not run, each in a schema transaction of its own
//! together with its ledger row ([`TypeqlMigrator`]).
//!
//! TypeDB has no migration tool, and `define` alone only adds. What changes or removes
//! something is a `redefine` or an `undefine`, one thing per query, and each
//! [`MigrationStep`] is one such query with its safety tier.
//!
//! # What a step can meet
//!
//! Every statement of a file and its ledger row are one transaction. When the server refuses
//! a statement, or refuses the commit for the data stored (a cardinality tightened below what
//! an instance owns is `CNT5`, at commit), nothing of the file is applied. Types with
//! instances cannot be removed (`SVL46`), nor an ownership or a played role that is in use
//! (`SVL51`), nor can an attribute type's value type change (`SVL50`): the data goes first,
//! in a migration written by hand.

mod applied_migration;
mod attribute_model;
mod constraints;
mod declarations;
mod diff;
mod live_schema;
mod migration_file;
mod migration_step;
mod object_kind;
mod object_model;
mod owns_model;
mod parse_schema;
mod reserved_prefix;
mod role_model;
mod schema_model;
mod snapshot_file;
mod typeql_migration_error;
mod typeql_migrations;
mod typeql_migrator;
mod typeql_schema;

pub use applied_migration::AppliedMigration;
pub use fundamental_db::migration::SafetyTier;
pub use live_schema::live_schema;
pub use migration_file::MigrationFile;
pub use migration_step::MigrationStep;
pub use reserved_prefix::RESERVED_PREFIX;
pub use schema_model::SchemaModel;
pub use typeql_migration_error::TypeqlMigrationError;
pub use typeql_migrations::TypeqlMigrations;
pub use typeql_migrator::TypeqlMigrator;
pub use typeql_schema::TypeqlSchema;
