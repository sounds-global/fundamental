//! What `migrate_main!` expands to compiles, without a warning, for the backend sets with
//! TypeDB: alone, and beside YSQL.
//!
//! Compiled and never run.

#![cfg(not(target_arch = "wasm32"))]
#![recursion_limit = "256"]
#![deny(warnings)]

use fundamental_db::migration::MigrationGuard;
use fundamental_typeql::migration::TypeqlSchema;

fn sql_pool() -> fundamental_sql::SqlPool {
    unimplemented!("never run")
}

fn typeql_pool() -> fundamental_typeql::TypeqlPool {
    unimplemented!("never run")
}

/// What an app shares between its migrate binary and its `tests/migrations.rs`.
fn schema() -> TypeqlSchema {
    TypeqlSchema::new()
}

mod typeql_only {
    use super::{MigrationGuard, schema, typeql_pool};

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        typeql = (typeql_pool(), schema),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}

mod beside_sql {
    use super::{MigrationGuard, schema, sql_pool, typeql_pool};

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        sql = (sql_pool(), []),
        typeql = (typeql_pool(), schema),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}
