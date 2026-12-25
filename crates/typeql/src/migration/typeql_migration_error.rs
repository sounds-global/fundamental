//! [`TypeqlMigrationError`]: what can go wrong generating, checking or applying a migration.

use fundamental_core::AnyError;
use fundamental_macros::Error;

use crate::TypeqlError;

/// What can go wrong collecting a schema, generating its migrations or applying them.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TypeqlMigrationError {
    /// An error from a lower layer with no more specific variant.
    Other(AnyError),

    /// The database refused, outside any one migration: reading the ledger, the schema, or
    /// opening a transaction.
    #[error(transparent)]
    Database(#[from] TypeqlError),

    /// The registered models do not make one schema: a label declared two ways, or a type
    /// named that is not registered.
    #[error(
        code = "TYPEQL_MIG_001",
        message = "The TypeDB models do not make one schema.",
        developer_message = "`{label}`: {reason}",
        status = 500
    )]
    InvalidSchema {
        /// The label the problem is at.
        label: String,
        /// What is wrong.
        reason: String,
    },

    /// A model uses a label under the prefix Fundamental keeps for its own types.
    #[error(
        code = "TYPEQL_MIG_002",
        message = "The TypeDB models do not make one schema.",
        developer_message = "`{label}` is reserved: labels starting with `fundamental-` are the framework's own",
        status = 500
    )]
    Reserved {
        /// The reserved label.
        label: String,
    },

    /// Schema text is not a `define` query this crate can read into a model.
    #[error(
        code = "TYPEQL_MIG_003",
        message = "The TypeDB schema could not be read.",
        developer_message = "the schema text cannot be read: {reason}",
        status = 500
    )]
    Unparsable {
        /// What could not be read.
        reason: String,
    },

    /// The models drop something without saying so. Nothing is generated.
    #[error(
        code = "TYPEQL_MIG_004",
        message = "The TypeDB models remove something without declaring it retired.",
        developer_message = "the models change what is stored without saying so:{report}",
        status = 409
    )]
    Refused {
        /// One line per undeclared change, each starting with a line break.
        report: String,
    },

    /// The models declare what no migration makes yet.
    #[error(
        code = "TYPEQL_MIG_005",
        message = "The TypeDB models and their migrations disagree.",
        developer_message = "the models declare what no migration makes yet; run `fun migrate generate <name>` to write:\n{report}",
        status = 409
    )]
    Pending {
        /// The statements the next migration would hold, one per line.
        report: String,
    },

    /// The snapshot is not the schema after the last migration file.
    #[error(
        code = "TYPEQL_MIG_006",
        message = "The TypeDB schema snapshot is out of date.",
        developer_message = "migrations/schema.tql is not the schema after the last migration: {reason}",
        status = 409
    )]
    Stale {
        /// What disagrees.
        reason: String,
    },

    /// A migration file or the snapshot could not be read or written.
    #[error(
        code = "TYPEQL_MIG_007",
        message = "A migration file could not be read or written.",
        developer_message = "`{path}`: {source}",
        status = 500
    )]
    Io {
        /// The file or directory.
        path: String,
        /// The operating system's refusal.
        #[source]
        source: std::io::Error,
    },

    /// A migration name holds something other than ASCII letters, digits, `.`, `_` and `-`.
    #[error(
        code = "TYPEQL_MIG_008",
        message = "That migration name cannot be used.",
        developer_message = "`{name}` cannot name a migration: use ASCII letters, digits, `.`, `_` and `-`",
        status = 400
    )]
    UnsafeName {
        /// The refused name.
        name: String,
    },

    /// A migration the database already ran has since been edited. Nothing is applied.
    #[error(
        code = "TYPEQL_MIG_009",
        message = "An applied migration was changed.",
        developer_message = "migration `{name}` changed after it was applied (applied {applied}, found {found}); a file a database may have run never changes, so put the change in a new file",
        status = 409
    )]
    MigrationChanged {
        /// The migration's name.
        name: String,
        /// The checksum recorded when it was applied.
        applied: String,
        /// The checksum of the file now.
        found: String,
    },

    /// A statement of a migration was refused, or its commit was. The migration's transaction
    /// did not commit: the schema and the ledger are as they were before it.
    #[error(
        code = "TYPEQL_MIG_010",
        message = "A migration failed.",
        developer_message = "migration `{name}` failed at step {step} of {total} (`{statement}`): {cause}",
        status = 500
    )]
    MigrationFailed {
        /// The migration's name.
        name: String,
        /// The statement that failed, counted from one; `total + 1` is the commit.
        step: usize,
        /// How many statements the migration holds.
        total: usize,
        /// The statement refused, or `commit`.
        statement: String,
        /// The database's refusal.
        #[source]
        cause: Box<TypeqlError>,
    },

    /// Another process held the schema lock for longer than the migrator waits.
    #[error(
        code = "TYPEQL_MIG_011",
        message = "The database is busy changing its schema. Try again shortly.",
        developer_message = "the schema lock was still held after {waited_ms} ms: {cause}",
        status = 503,
        retryable
    )]
    LockHeld {
        /// How long the migrator waited.
        waited_ms: u64,
        /// The last refusal.
        #[source]
        cause: Box<TypeqlError>,
    },

    /// A field that is stored became encrypted, or stopped being encrypted, under the label
    /// it had, with no transition between: what is stored under it is not what the models
    /// would read. Nothing is generated.
    #[error(
        code = "TYPEQL_MIG_012",
        message = "The TypeDB models change whether a stored field is encrypted.",
        developer_message = "the models change whether a stored field is encrypted:{report}",
        status = 409
    )]
    Resealed {
        /// One line per attribute type, each starting with a line break.
        report: String,
    },

    /// A migration gives an attribute type the marker of an encrypted field while a value
    /// stored under it is still plain text. The migration's transaction did not commit: the
    /// schema and the ledger are as they were before it.
    #[error(
        code = "TYPEQL_MIG_020",
        message = "A migration failed: stored values are not encrypted yet.",
        developer_message = "migration `{name}` failed at step {step} of {total} (`{statement}`): a value stored under the attribute type is still plain text, so it cannot become an encrypted field's. Seal what is stored with `seal_stored`, on the repository of each model that holds the field marked `sealing`, until `stored_plain` answers zero, then apply again. Code that still declares the field a plain `String` keeps writing plain text: it must be gone first. {cause}",
        status = 409
    )]
    StillPlain {
        /// The migration's name.
        name: String,
        /// The statement that failed, counted from one.
        step: usize,
        /// How many statements the migration holds.
        total: usize,
        /// The statement refused.
        statement: String,
        /// The database's refusal.
        #[source]
        cause: Box<TypeqlError>,
    },

    /// A migration makes an attribute type in transition hold plain values while a value
    /// stored under it is still a ciphertext envelope. The migration's transaction did not
    /// commit: the schema and the ledger are as they were before it.
    #[error(
        code = "TYPEQL_MIG_021",
        message = "A migration failed: stored values are still encrypted.",
        developer_message = "migration `{name}` failed at step {step} of {total}: {count} value(s) stored under `{attribute}` are still ciphertext, which a plain field would read as the value. Open what is stored with `open_stored` on the repository of each model that holds the field, until `stored_sealed` answers zero, then apply again. Code that still declares the field encrypted keeps writing ciphertext: it must be gone first",
        status = 409
    )]
    StillSealed {
        /// The migration's name.
        name: String,
        /// The statement that counted them, from one.
        step: usize,
        /// How many statements the migration holds.
        total: usize,
        /// The label of the attribute type.
        attribute: String,
        /// How many values under it are still envelopes.
        count: u64,
    },
}
