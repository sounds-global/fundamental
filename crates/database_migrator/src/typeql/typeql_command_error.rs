//! [`TypeqlCommandError`]: what a migrate command answers when it cannot run for TypeDB.

use fundamental_macros::Error;

/// A migrate command that cannot run for TypeDB, said in full instead of doing nothing.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TypeqlCommandError {
    /// A TypeDB command was run on a runner that was given no TypeDB models.
    #[error(
        code = "MIGRATE_TYPEQL_001",
        message = "this runner has no TypeDB models: register them with \
                   `MigrateRunner::typeql_schema`, or `migrate_main!`'s \
                   `typeql = (<connection>, <schema fn>)`",
        status = 500
    )]
    NoSchema,

    /// `resolve` named a TypeDB migration. There is never one to settle: a file's statements and
    /// its ledger row commit in one transaction, so a failed migration applied nothing.
    #[error(
        code = "MIGRATE_TYPEQL_002",
        message = "{name} is a TypeDB migration and has nothing to resolve: its statements and \
                   its ledger row commit in one transaction, so a failed one applied nothing; \
                   fix what refused it, then run `migrate apply` again",
        status = 409
    )]
    NothingToResolve {
        /// The migration named.
        name: String,
    },
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::TypeqlCommandError;

    #[test]
    fn a_resolve_of_a_typedb_migration_says_why_there_is_nothing_to_settle() {
        let refused = TypeqlCommandError::NothingToResolve {
            name: "0002_nickname".to_owned(),
        };
        assert_eq!(refused.error_code(), "MIGRATE_TYPEQL_002");
        assert_eq!(refused.http_status_code(), 409);
        let said = refused.to_string();
        assert!(
            said.starts_with("0002_nickname is a TypeDB migration"),
            "{said}"
        );
        assert!(said.contains("one transaction"), "{said}");
        assert!(said.contains("migrate apply"), "{said}");
    }

    #[test]
    fn a_runner_with_no_typedb_models_says_how_to_register_them() {
        let refused = TypeqlCommandError::NoSchema;
        assert_eq!(refused.error_code(), "MIGRATE_TYPEQL_001");
        assert_eq!(refused.http_status_code(), 500);
        assert!(refused.to_string().contains("typeql_schema"), "{refused}");
    }
}
