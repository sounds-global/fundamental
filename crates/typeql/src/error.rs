//! TypeDB error type, classified by the server's error codes.

use fundamental_core::AnyError;
use fundamental_core::model::typeql::{DecodeRefusal, SealRefusal};
use fundamental_db::DatabaseError;
use fundamental_macros::Error;
use fundamental_secrets::SecretError;

/// What can go wrong talking to TypeDB.
///
/// A server error is classified by its stable code (`CNT9`, `STC2`, …), never by its message.
/// The codes a variant stands for are listed on it; a code with no variant of its own is
/// [`Server`](Self::Server), which still carries it.
///
/// The server's own account of a refusal is kept in the variant's `detail` field, for code to
/// read ([`server_detail`](Self::server_detail)). It can quote the value it refused, such as
/// the address a unique violation is about, so it is in neither message of the error: the
/// message a user reads is fixed text, and the developer message names the server's code
/// alone. `Debug` prints every field, `detail` among them: this crate logs an error's `Debug`
/// at `trace` only, and a caller that logs one says by its code what happened.
#[derive(Debug, Error)]
#[error_into(DatabaseError)]
#[non_exhaustive]
pub enum TypeqlError {
    /// An error from a lower layer with no more specific variant.
    Other(AnyError),

    /// A value that must be unique is already owned by another instance: a `@key` or a
    /// `@unique` ownership (`CNT9`). Refused by the statement that writes it.
    #[error(
        code = "TYPEQL_001",
        message = "That value is already in use.",
        developer_message = "unique or key violation [{code}]",
        status = 409
    )]
    UniqueViolation {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// An instance owns too few or too many of an attribute, such as a missing key (`CNT5`).
    /// Checked when the transaction commits.
    #[error(
        code = "TYPEQL_002",
        message = "A required value is missing, or there are too many of one.",
        developer_message = "cardinality violation [{code}]",
        status = 400
    )]
    Cardinality {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// A value breaks its `@regex` (`CNT6`), `@range` (`CNT7`) or `@values` (`CNT8`)
    /// constraint. Refused by the statement that writes it.
    #[error(
        code = "TYPEQL_003",
        message = "A value is not one its field accepts.",
        developer_message = "value constraint violation [{code}]",
        status = 400
    )]
    ValueConstraint {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// A value is not of the value type its attribute holds (`DVL15`).
    #[error(
        code = "TYPEQL_004",
        message = "A value is of the wrong type.",
        developer_message = "value type mismatch [{code}]",
        status = 400
    )]
    TypeMismatch {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// The transaction conflicts with one that committed first (`STC2`). Nothing was written:
    /// run the whole transaction again, as [`TypeqlPool::transaction`](crate::TypeqlPool::transaction)
    /// does.
    #[error(
        code = "TYPEQL_005",
        message = "The change conflicted with another one. Try again.",
        developer_message = "isolation conflict [{code}]",
        status = 409,
        retryable
    )]
    Conflict {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// A transaction or a query outlived its time limit (`TXN1`, `TSV17`).
    ///
    /// Not retryable: the limit says nothing about what ran before it.
    #[error(
        code = "TYPEQL_006",
        message = "The database took too long to answer.",
        developer_message = "timeout [{code}]",
        status = 503
    )]
    Timeout {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// The schema lock was not free in time (`TXN2`): a schema transaction is open, or one was
    /// asked for while others write. Nothing ran, so asking again is safe.
    #[error(
        code = "TYPEQL_007",
        message = "The database is busy changing its schema. Try again shortly.",
        developer_message = "schema lock not acquired [{code}]",
        status = 503,
        retryable
    )]
    SchemaLocked {
        /// The server's error code.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// The server could not be reached, or the connection or the transaction was closed.
    ///
    /// Not retryable: a commit whose answer was lost may have been applied.
    #[error(
        code = "TYPEQL_008",
        message = "Something went wrong while connecting to the database.",
        developer_message = "connection error: {detail}",
        status = 503
    )]
    Connection {
        /// The driver's own account.
        detail: String,
    },

    /// What TypeDB returned for an instance is not its model: the stored schema and the model
    /// have drifted apart.
    #[error(
        code = "TYPEQL_009",
        message = "Something went wrong while reading stored data.",
        developer_message = "a `{entity}` could not be decoded: {refusal}",
        status = 500
    )]
    Decode {
        /// The label of the entity type being read.
        entity: &'static str,
        /// Why the attributes read are not the model.
        #[source]
        refusal: DecodeRefusal,
    },

    /// The server refused with a code this crate gives no variant of its own.
    #[error(
        code = "TYPEQL_010",
        message = "Something went wrong while executing the query.",
        developer_message = "TypeDB error [{code}]",
        status = 500
    )]
    Server {
        /// The server's error code, or empty when it gave none.
        code: String,
        /// The server's own account.
        detail: String,
    },

    /// An answer holds a value of a type no model field can be: a `decimal`, a `duration` or a
    /// struct.
    #[error(
        code = "TYPEQL_011",
        message = "Something went wrong while reading stored data.",
        developer_message = "a `{value_type}` value cannot be read: no model field holds one",
        status = 500
    )]
    UnsupportedValue {
        /// The value type's name in TypeQL.
        value_type: String,
    },

    /// A [`Query`](crate::Query) binds a value under a name that is no plain identifier.
    #[error(
        code = "TYPEQL_012",
        message = "Something went wrong while executing the query.",
        developer_message = "`{name}` cannot name a bound variable",
        status = 500
    )]
    InvalidBinding {
        /// The refused name.
        name: String,
    },

    /// A model's declared types cannot be queried: a label TypeQL cannot name, or no key.
    #[error(
        code = "TYPEQL_013",
        message = "Something went wrong while executing the query.",
        developer_message = "the model of `{entity}` cannot be queried: {reason}",
        status = 500
    )]
    InvalidModel {
        /// The label of the entity type.
        entity: &'static str,
        /// What is wrong with it.
        reason: String,
    },

    /// An update named an instance that is not stored.
    #[error(
        code = "TYPEQL_014",
        message = "Record not found.",
        developer_message = "no `{entity}` has that key",
        status = 404
    )]
    NotFound {
        /// The label of the entity type.
        entity: &'static str,
    },

    /// The configuration cannot open a connection.
    #[error(
        code = "TYPEQL_015",
        message = "Something went wrong while trying to configure the database.",
        developer_message = "configuration error: {reason}",
        status = 500
    )]
    Config {
        /// What is wrong with it.
        reason: String,
    },

    /// A query answered in a shape its caller cannot read, such as a count with no row.
    #[error(
        code = "TYPEQL_016",
        message = "Something went wrong while executing the query.",
        developer_message = "the answer is not {expected}",
        status = 500
    )]
    UnexpectedAnswer {
        /// What the caller needed.
        expected: &'static str,
    },

    /// A relation names, in one of its roles, the id of a player that is not stored. Nothing
    /// was written.
    #[error(
        code = "TYPEQL_017",
        message = "A record this one refers to was not found.",
        developer_message = "a `{relation}` names a player of `{role}` that is not stored",
        status = 404
    )]
    PlayerNotFound {
        /// The label of the relation type.
        relation: &'static str,
        /// The name of the role whose player is missing.
        role: &'static str,
    },

    /// A relation has no player in any role. TypeDB removes such a relation when the
    /// transaction commits, so it is refused before anything is written.
    #[error(
        code = "TYPEQL_018",
        message = "A relation needs at least one participant.",
        developer_message = "a `{relation}` with no player in any role cannot be stored",
        status = 400
    )]
    NoPlayers {
        /// The label of the relation type.
        relation: &'static str,
    },

    /// A relation identified by its players is already stored with exactly these players.
    #[error(
        code = "TYPEQL_019",
        message = "That relation already exists.",
        developer_message = "a `{relation}` with exactly these players is already stored",
        status = 409
    )]
    DuplicateRelation {
        /// The label of the relation type.
        relation: &'static str,
    },

    /// A `define`, `redefine` or `undefine` was handed to a pool as a query. The schema changes
    /// through [migrations](crate::migration), never through a query.
    #[error(
        code = "TYPEQL_020",
        message = "Something went wrong while executing the query.",
        developer_message = "a schema query is not run as a query: declare the change in the models and generate a migration (`fundamental_typeql::migration`)",
        status = 500
    )]
    SchemaQuery,

    /// A query's text cannot be run: it is not TypeQL, a label written into it cannot be one,
    /// or it compares two literals, which TypeDB 3.15.0 does not survive. Nothing was sent.
    #[error(
        code = "TYPEQL_021",
        message = "Something went wrong while executing the query.",
        developer_message = "the query cannot be run: {reason}",
        status = 500
    )]
    InvalidQuery {
        /// What is wrong with it.
        reason: String,
    },

    /// A row could not be read into the type asked for: a variable the query did not answer,
    /// or one that holds something else than its field does.
    #[error(
        code = "TYPEQL_022",
        message = "Something went wrong while reading stored data.",
        developer_message = "the variable `${variable}` of a row could not be read: {reason}",
        status = 500
    )]
    Column {
        /// The variable, without its `$`, or its position in the row for a tuple.
        variable: String,
        /// Why it could not be read.
        reason: String,
    },

    /// A `fetch` document could not be read into the type asked for.
    #[error(
        code = "TYPEQL_023",
        message = "Something went wrong while reading stored data.",
        developer_message = "a fetched document could not be read at `{path}`: {reason}",
        status = 500
    )]
    Document {
        /// Where in the document the reading failed, as `employers[0].name`; `.` for its root.
        path: String,
        /// Why it could not be read.
        reason: String,
    },

    /// The schema's functions recurse through a negation, a reduction or a single return
    /// (`FUN9`): TypeDB cannot stratify them. Refused when the schema transaction commits.
    #[error(
        code = "TYPEQL_024",
        message = "Something went wrong while changing the schema.",
        developer_message = "a function recurses through a negation, a reduction or a single return [{code}]",
        status = 500
    )]
    FunctionRecursion {
        /// The server's error code.
        code: String,
        /// The server's own account, which names the functions of the cycle.
        detail: String,
    },

    /// A soft delete, a restore or a read of only the deleted was asked of a model that is not
    /// declared `soft_delete`, so it has no marker to set or to ask for.
    #[error(
        code = "TYPEQL_030",
        message = "Something went wrong while executing the query.",
        developer_message = "`{entity}` is not declared `soft_delete`: delete it, or declare it soft-deletable",
        status = 500
    )]
    NotSoftDeletable {
        /// The label of the entity or relation type.
        entity: &'static str,
    },

    /// A model with an encrypted field was written or read through a pool that has no key
    /// manager, or by a build without the `encryption` feature. Nothing was written.
    #[error(
        code = "TYPEQL_031",
        message = "Something went wrong while executing the query.",
        developer_message = "`{entity}` holds the encrypted `{attribute}`, and its pool has no key manager: attach one with `with_key_manager`, which the `encryption` feature adds",
        status = 500
    )]
    NoKeyManager {
        /// The label of the entity or relation type.
        entity: &'static str,
        /// The label of the encrypted field's attribute type.
        attribute: &'static str,
    },

    /// An encrypted field was not sealed, or what is stored for it was not opened: the key is
    /// not held, the stored value is no envelope, or it does not authenticate for the instance
    /// and the attribute it was read for.
    #[error(
        code = "TYPEQL_032",
        message = "Something went wrong while reading stored data.",
        developer_message = "the encrypted `{attribute}` of a `{entity}` was refused: {refusal}",
        status = 500
    )]
    Sealed {
        /// The label of the entity or relation type.
        entity: &'static str,
        /// The label of the encrypted field's attribute type.
        attribute: &'static str,
        /// Why it was refused.
        #[source]
        refusal: SealRefusal,
    },

    /// A reseal was asked of a repository that runs inside a transaction. A reseal commits
    /// batch by batch, each in a transaction of its own, so it runs on a pool's repository.
    /// Nothing was read or written.
    #[error(
        code = "TYPEQL_045",
        message = "Something went wrong while executing the query.",
        developer_message = "the `{entity}` repository of a transaction cannot reseal: a reseal commits in batches, so ask the pool's repository",
        status = 500
    )]
    ResealInTransaction {
        /// The label of the entity or relation type.
        entity: &'static str,
    },

    /// No database credential could be leased from the credential source a connection names:
    /// the vault could not be reached, or it refused the lease. Nothing was connected.
    ///
    /// It answers 503 and is not retryable whatever its cause; the cause keeps its own code and
    /// `retryable` flag in the chain.
    #[error(
        code = "TYPEQL_033",
        message = "No database credential could be leased from the credential source",
        status = 503
    )]
    CredentialUnleased {
        /// Why the credential source gave no credential.
        #[source]
        source: SecretError,
    },

    /// The pool was built by
    /// [`TypeqlConnections::unconnected`](crate::TypeqlConnections::unconnected) to check a
    /// configuration, and was asked for a transaction, a health check or the schema. It never
    /// connects, now or later: no server was asked, and none is down.
    ///
    /// A defect of the program that used it, not an outage: not retryable.
    #[error(
        code = "TYPEQL_034",
        message = "This database pool only checks configuration and never connects.",
        developer_message = "the pool of `{database}` was built only to check configuration \
                             (`TypeqlConnections::unconnected`, as `check-config` does) and never \
                             connects: nothing was sent, and no server is unreachable. Use a pool \
                             a serve or `TypeqlConnections::from_settings` opened",
        status = 500
    )]
    Unconnected {
        /// The database the pool stands for.
        database: String,
    },

    /// Sealing or opening the stored values of a field in transition was asked of a
    /// repository that runs inside a transaction. The run commits batch by batch, each in a
    /// transaction of its own, so it runs on a pool's repository. Nothing was read or written.
    #[error(
        code = "TYPEQL_050",
        message = "Something went wrong while executing the query.",
        developer_message = "the `{entity}` repository of a transaction cannot convert stored values in place: `seal_stored` and `open_stored` commit in batches, so ask the pool's repository",
        status = 500
    )]
    ConvertInTransaction {
        /// The label of the entity or relation type.
        entity: &'static str,
    },
}

impl TypeqlError {
    /// The error of an encrypted `attribute` of an `entity` that was refused.
    pub(crate) const fn sealed(
        entity: &'static str,
        attribute: &'static str,
        refusal: SealRefusal,
    ) -> Self {
        match refusal {
            SealRefusal::NoKeyManager => Self::NoKeyManager { entity, attribute },
            _ => Self::Sealed {
                entity,
                attribute,
                refusal,
            },
        }
    }

    /// The error of an `entity` that was read and is not its model: [`Decode`](Self::Decode),
    /// or what an encrypted field's refusal stands for.
    pub(crate) fn decode(entity: &'static str, refusal: DecodeRefusal) -> Self {
        match refusal {
            DecodeRefusal::Sealed { attribute, refusal } => {
                Self::sealed(entity, attribute, refusal)
            }
            refusal => Self::Decode { entity, refusal },
        }
    }

    /// The error a server refusal stands for.
    ///
    /// `codes` are the refusal's codes from the outermost in: a refusal is a chain of causes,
    /// and the code that says what happened is often an inner one. The first code this crate
    /// has a variant for decides; with none, the refusal is [`Server`](Self::Server) under its
    /// outermost code.
    ///
    /// ```
    /// use fundamental_typeql::TypeqlError;
    ///
    /// let refused = TypeqlError::from_server_codes(["QEX8", "CNT9"], "key taken");
    /// assert!(matches!(refused, TypeqlError::UniqueViolation { .. }));
    /// assert!(TypeqlError::from_server_codes(["STC2"], "conflict").is_retryable());
    /// ```
    #[must_use]
    pub fn from_server_codes<'c>(
        codes: impl IntoIterator<Item = &'c str>,
        detail: impl Into<String>,
    ) -> Self {
        let detail = detail.into();
        let mut outermost = None;
        for code in codes {
            let known = code.to_owned();
            match code {
                "CNT9" => {
                    return Self::UniqueViolation {
                        code: known,
                        detail,
                    };
                }
                "CNT5" => {
                    return Self::Cardinality {
                        code: known,
                        detail,
                    };
                }
                "CNT6" | "CNT7" | "CNT8" => {
                    return Self::ValueConstraint {
                        code: known,
                        detail,
                    };
                }
                "DVL15" => {
                    return Self::TypeMismatch {
                        code: known,
                        detail,
                    };
                }
                "STC2" => {
                    return Self::Conflict {
                        code: known,
                        detail,
                    };
                }
                "TXN1" | "TSV17" => {
                    return Self::Timeout {
                        code: known,
                        detail,
                    };
                }
                "TXN2" | "FUN9" => return Self::schema_refusal(known, detail),
                _ => {
                    outermost.get_or_insert(known);
                }
            }
        }
        Self::Server {
            code: outermost.unwrap_or_default(),
            detail,
        }
    }

    /// What a refusal of a schema transaction under `code` stands for: functions that cannot
    /// be stratified (`FUN9`), or the schema lock held by another (`TXN2`).
    fn schema_refusal(code: String, detail: String) -> Self {
        if code == "FUN9" {
            Self::FunctionRecursion { code, detail }
        } else {
            Self::SchemaLocked { code, detail }
        }
    }

    /// Whether running the same work again can succeed: a [`Conflict`](Self::Conflict) or a
    /// [`SchemaLocked`](Self::SchemaLocked), after which nothing was written.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        fundamental_core::Error::is_retryable(self)
    }

    /// Whether this is the conflict a transaction is run again for.
    #[must_use]
    pub const fn is_conflict(&self) -> bool {
        matches!(self, Self::Conflict { .. })
    }

    /// The server's error code, for the variants that carry one.
    #[must_use]
    pub fn server_code(&self) -> Option<&str> {
        match self {
            Self::UniqueViolation { code, .. }
            | Self::Cardinality { code, .. }
            | Self::ValueConstraint { code, .. }
            | Self::TypeMismatch { code, .. }
            | Self::Conflict { code, .. }
            | Self::Timeout { code, .. }
            | Self::SchemaLocked { code, .. }
            | Self::FunctionRecursion { code, .. }
            | Self::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    /// The server's own account of the refusal, for the variants that carry one.
    ///
    /// It can quote the value that was refused: read it in code, and keep it out of logs and
    /// out of anything a user is shown.
    #[must_use]
    pub fn server_detail(&self) -> Option<&str> {
        match self {
            Self::UniqueViolation { detail, .. }
            | Self::Cardinality { detail, .. }
            | Self::ValueConstraint { detail, .. }
            | Self::TypeMismatch { detail, .. }
            | Self::Conflict { detail, .. }
            | Self::Timeout { detail, .. }
            | Self::SchemaLocked { detail, .. }
            | Self::FunctionRecursion { detail, .. }
            | Self::Server { detail, .. } => Some(detail),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::*;

    #[test]
    fn the_servers_account_is_in_the_detail_and_in_neither_message() {
        let account = "key `ada@example.org` of `person-email` is taken";
        for code in [
            "CNT9", "CNT5", "CNT6", "DVL15", "STC2", "TXN1", "TXN2", "XYZ1",
        ] {
            let refused = TypeqlError::from_server_codes([code], account);
            assert_eq!(refused.server_detail(), Some(account), "{code}");
            let developer = refused.developer_message().unwrap_or_default();
            assert!(!refused.display_message().contains("ada"), "{code}");
            assert!(!developer.contains("ada"), "{code}: {developer}");
            assert!(developer.contains(code), "{code}: {developer}");
            assert!(!refused.to_string().contains("ada"), "{code}");
            let flattened = DatabaseError::from(refused);
            let developer = flattened.developer_message().unwrap_or_default();
            assert!(!flattened.display_message().contains("ada"), "{code}");
            assert!(!developer.contains("ada"), "{code}: {developer}");
            assert!(!flattened.to_string().contains("ada"), "{code}");
        }
        let local = TypeqlError::NotFound { entity: "person" };
        assert_eq!(local.server_detail(), None);
    }

    fn classified(code: &'static str) -> TypeqlError {
        TypeqlError::from_server_codes([code], "detail")
    }

    #[test]
    fn a_key_or_unique_violation_is_a_conflict_status_and_not_retryable() {
        let refused = classified("CNT9");
        assert!(matches!(refused, TypeqlError::UniqueViolation { .. }));
        assert_eq!(refused.error_code(), "TYPEQL_001");
        assert_eq!(refused.http_status_code(), 409);
        assert!(!refused.is_retryable());
    }

    #[test]
    fn a_cardinality_violation_is_a_bad_request() {
        let refused = classified("CNT5");
        assert!(matches!(refused, TypeqlError::Cardinality { .. }));
        assert_eq!(refused.error_code(), "TYPEQL_002");
        assert_eq!(refused.http_status_code(), 400);
    }

    #[test]
    fn a_regex_a_range_and_a_values_violation_are_one_variant() {
        for code in ["CNT6", "CNT7", "CNT8"] {
            let refused = classified(code);
            assert!(matches!(refused, TypeqlError::ValueConstraint { .. }));
            assert_eq!(refused.error_code(), "TYPEQL_003");
            assert_eq!(refused.server_code(), Some(code));
        }
    }

    #[test]
    fn a_type_mismatch_is_a_bad_request() {
        let refused = classified("DVL15");
        assert!(matches!(refused, TypeqlError::TypeMismatch { .. }));
        assert_eq!(refused.http_status_code(), 400);
    }

    #[test]
    fn an_isolation_conflict_is_retryable() {
        let refused = classified("STC2");
        assert!(refused.is_conflict());
        assert!(refused.is_retryable());
        assert_eq!(refused.error_code(), "TYPEQL_005");
        assert_eq!(refused.http_status_code(), 409);
    }

    #[test]
    fn a_timeout_is_not_run_again() {
        for code in ["TXN1", "TSV17"] {
            let refused = classified(code);
            assert!(matches!(refused, TypeqlError::Timeout { .. }));
            assert!(!refused.is_retryable());
            assert_eq!(refused.http_status_code(), 503);
        }
    }

    #[test]
    fn a_held_schema_lock_is_retryable_and_no_conflict() {
        let refused = classified("TXN2");
        assert!(matches!(refused, TypeqlError::SchemaLocked { .. }));
        assert!(refused.is_retryable());
        assert!(!refused.is_conflict());
    }

    #[test]
    fn an_inner_code_decides_over_an_outer_one_with_no_variant() {
        let refused = TypeqlError::from_server_codes(["TSV9", "QEX8", "CNT9"], "detail");
        assert_eq!(refused.server_code(), Some("CNT9"));
    }

    #[test]
    fn an_unknown_code_is_kept_as_the_outermost() {
        let refused = TypeqlError::from_server_codes(["TSV9", "QEX8"], "detail");
        assert!(matches!(refused, TypeqlError::Server { .. }));
        assert_eq!(refused.server_code(), Some("TSV9"));
        assert_eq!(refused.error_code(), "TYPEQL_010");
        let bare = TypeqlError::from_server_codes([], "detail");
        assert_eq!(bare.server_code(), Some(""));
    }

    #[test]
    fn a_decode_refusal_is_kept_as_the_source() {
        use std::error::Error as _;

        let refused = TypeqlError::Decode {
            entity: "person",
            refusal: DecodeRefusal::Missing {
                attribute: "person-name",
            },
        };
        assert_eq!(refused.error_code(), "TYPEQL_009");
        assert!(refused.source().is_some());
        assert_eq!(refused.server_code(), None);
    }

    #[test]
    fn a_relations_refusals_name_the_relation_and_carry_their_status() {
        let missing = TypeqlError::PlayerNotFound {
            relation: "employment",
            role: "employee",
        };
        assert_eq!(missing.error_code(), "TYPEQL_017");
        assert_eq!(missing.http_status_code(), 404);
        assert_eq!(missing.server_code(), None);
        let nobody = TypeqlError::NoPlayers {
            relation: "employment",
        };
        assert_eq!(nobody.error_code(), "TYPEQL_018");
        assert_eq!(nobody.http_status_code(), 400);
        let twice = TypeqlError::DuplicateRelation {
            relation: "employment",
        };
        assert_eq!(twice.error_code(), "TYPEQL_019");
        assert_eq!(twice.http_status_code(), 409);
        assert!(!twice.is_retryable());
        assert_eq!(twice.server_code(), None);
    }

    #[test]
    fn it_becomes_a_database_error_that_keeps_its_code_and_status() {
        let database: DatabaseError = classified("STC2").into();
        assert_eq!(database.error_code(), "TYPEQL_005");
        assert_eq!(database.http_status_code(), 409);
        assert!(fundamental_core::Error::is_retryable(&database));
    }
}
