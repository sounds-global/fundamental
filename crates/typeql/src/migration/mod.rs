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
//! # The workflow
//!
//! 1. Register the models in one function the crate's test and its migrate binary share.
//!    A diff alone cannot tell a rename from a drop and an add, so what was renamed or
//!    retired is said, in one of two places:
//!
//!    - **On the model**, beside what changed, while there is a model to say it: `was = "…"`
//!      on the struct, a field or a role, and `retired(owns = […], roles = […])` on the
//!      struct. Registering the model reads them. This is the way to prefer.
//!    - **In the registry**, for what no model is left to say: a whole type that is gone
//!      ([`retired`](TypeqlSchema::retired)), a function that is gone
//!      ([`retired_function`](TypeqlSchema::retired_function)), and a type registered by
//!      hand, which has no derive ([`renamed`](TypeqlSchema::renamed),
//!      [`renamed_role`](TypeqlSchema::renamed_role),
//!      [`retired_owns`](TypeqlSchema::retired_owns),
//!      [`retired_role`](TypeqlSchema::retired_role)).
//!
//!    ```
//!    use fundamental_macros::Entity;
//!    use fundamental_typeql::migration::TypeqlSchema;
//!
//!    /// Was `user`; it gave up its fax number on purpose.
//!    #[derive(Entity)]
//!    #[entity(was = "user", retired(owns = ["user-fax"]))]
//!    struct Person {
//!        #[entity(id, was = "user-id")]
//!        id: String,
//!    }
//!
//!    pub fn schema() -> TypeqlSchema {
//!        TypeqlSchema::new()
//!            .entity::<Person>() // renamed with its data kept, as the model says
//!            .retired("fax-machine") // no model is left: without this the drop is refused
//!    }
//!    # assert!(schema().model().is_ok());
//!    ```
//!
//!    Both say the same thing to the generator. A declaration stays until every database
//!    has run its file.
//! 2. Hold one test, `tests/migrations.rs`, named `the_models_are_their_migrations`, calling
//!    [`TypeqlMigrations::the_models_are_their_migrations`]. In CI it fails while the models
//!    declare what no file makes.
//! 3. After changing a model, `fun migrate generate <name>` runs that test to write
//!    `migrations/typeql/<number>_<name>.up.tql` and the snapshot `migrations/schema.tql`:
//!    the schema after the last file, with that file's checksum. Commit both. A migration
//!    written by hand (`fun migrate create <name> --engine typeql`, for data that must move
//!    first) is followed by `fun migrate generate baseline`, which records the snapshot.
//! 4. Declare the database in the app's migrate binary, beside any other engine:
//!
//!    ```text
//!    fundamental::migrate_main! {
//!        app = "main",
//!        migrations_dir = "apps/main/migrations",
//!        guard = MigrationGuard::unenforced(),
//!        typeql = (connect_typedb(app).await?, my_app::graph::schema),
//!    }
//!    ```
//!
//! 5. Run it:
//!
//!    | Command | For TypeDB |
//!    | --- | --- |
//!    | `fun migrate apply` | Runs the files the ledger does not name, in order. Running it again runs nothing. |
//!    | `fun migrate status` | Lists each migration: `applied`, with its time and checksum, or `pending`. |
//!    | `fun migrate check` | Refuses models no file makes (`TYPEQL_MIG_005`, with the statements) and files not applied (`MIGRATE_008`); reports the statements the live schema is short of. |
//!    | `fun migrate verify` | Checks that the models, the snapshot and the files agree. Nothing is replayed. |
//!    | `fun migrate list` | Lists the files, under the engine `typeql`. |
//!    | `fun migrate resolve <name>` | Refused (`MIGRATE_TYPEQL_002`): a failed file applied nothing, so run `apply` again. |
//!    | `fun migrate regenerate`, `rebase` | Rewrite SQL files only; a TypeDB crate's test says so and checks. |
//!
//! # Safety tiers
//!
//! Every statement has a [`SafetyTier`], and a generated file says it in a comment above each
//! statement that is not safe:
//!
//! - **safe**: adds something nothing stored can contradict, such as a new type or an optional
//!   ownership.
//! - **review**: the data stored may refuse it, or queries must follow it: a cardinality or a
//!   constraint tightened, a rename.
//! - **destructive**: the `undefine` of a type, an ownership, a role or a function, generated
//!   only for what was declared retired, by a model (`retired(owns = […], roles = […])`) or by
//!   the registry ([`retired`](TypeqlSchema::retired) and its siblings), and refused by the
//!   server while instances exist. A label that disappears with no such declaration is refused
//!   by the generator ([`TypeqlMigrationError::Refused`]) and nothing is written.
//!
//! # What a step can meet
//!
//! Every statement of a file and its ledger row are one transaction. When the server refuses
//! a statement, or refuses the commit for the data stored (a cardinality tightened below what
//! an instance owns is `CNT5`, at commit), nothing of the file is applied. Types with
//! instances cannot be removed (`SVL46`), nor an ownership or a played role that is in use
//! (`SVL51`), nor can an attribute type's value type change (`SVL50`): the data goes first,
//! in a migration written by hand.
//!
//! # Encrypted fields
//!
//! The attribute type of an encrypted field carries a marker, a `@regex` only the envelope
//! of a ciphertext matches
//! ([`SealedField::MARKER`](fundamental_core::model::typeql::SealedField::MARKER)), so a
//! schema tells it from a plain `string`. A stored field that becomes encrypted, or plain
//! again, under the label it has is refused by the generator
//! ([`TypeqlMigrationError::Resealed`]): what is stored would not be what the model reads.
//! Add the new field under another name, move each value through a repository, and retire
//! the old one; or convert the field in place, through a transition.
//!
//! A field in transition (`sealing`, `unsealing`) has a marker of its own, a `@regex` every
//! string matches
//! ([`SealedField::SEALING`](fundamental_core::model::typeql::SealedField::SEALING),
//! [`UNSEALING`](fundamental_core::model::typeql::SealedField::UNSEALING)), so the schema
//! records the transition and the generator sees each of its ends as a change:
//!
//! | From | To | Generated, for review |
//! |---|---|---|
//! | plain | `sealing` | `define … @regex(SEALING)` |
//! | `sealing` | encrypted | `redefine … @regex(MARKER)`, which the server refuses while a value is plain text ([`TypeqlMigrationError::StillPlain`]) |
//! | encrypted | `unsealing` | `redefine … @regex(UNSEALING)` |
//! | `unsealing` | plain | a query that counts the envelopes left, then `undefine @regex …` |
//!
//! The server checks nothing when a `@regex` is taken away, so the last one is checked by
//! [`TypeqlMigrator`]: it reads the count and refuses the migration when an envelope is left
//! ([`TypeqlMigrationError::StillSealed`]), in the schema transaction the `undefine` runs
//! in. A transition may also turn back, `sealing` to `unsealing` or to plain, under the same
//! check. The values are converted between the two migrations by the repository
//! (`seal_stored`, `open_stored`).
//!
//! [`TypeqlMigrations::drift`] reports a database that holds such an attribute
//! type without its marker, as the statement that gives it, which the server refuses while
//! a stored value is no envelope (`CNT6`).

mod applied_migration;
mod attribute_model;
mod constraints;
mod declarations;
mod dialect;
mod diff;
mod envelope_guard;
mod live_schema;
mod migration_file;
mod migration_step;
mod object_kind;
mod object_model;
mod owns_model;
mod parse_schema;
mod resealing;
mod reserved_prefix;
mod role_model;
mod schema_model;
mod sealed_model;
mod server_spelling;
mod snapshot_file;
mod stored_as;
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
pub use sealed_model::SealedModel;
pub use typeql_migration_error::TypeqlMigrationError;
pub use typeql_migrations::TypeqlMigrations;
pub use typeql_migrator::TypeqlMigrator;
pub use typeql_schema::TypeqlSchema;
