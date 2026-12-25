//! What `migrate_main!` expands to compiles, without a warning and at the compiler's default
//! query depth, for each set of backends an app can declare without YCQL. Compiled and never run.

#![cfg(not(target_arch = "wasm32"))]
#![deny(warnings)]

use fundamental_db::migration::MigrationGuard;

fn sql_pool() -> fundamental_sql::SqlPool {
    unimplemented!("never run")
}

fn offline_db() -> fundamental_offline::db::OfflineDatabase {
    unimplemented!("never run")
}

mod sql_and_offline {
    use super::{MigrationGuard, offline_db, sql_pool};

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        sql = (sql_pool(), []),
        offline = (offline_db(), []),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}

/// Listed models reach `stale` and `reseal` whatever traits they have: one with a repository,
/// one declared without its row conversion, and the app's own key manager.
mod sql_with_models_and_its_own_keys {
    use fundamental_core::secrets::SecretString;
    use fundamental_encryption::SharedKeyManager;
    use fundamental_macros::Model;

    use super::{MigrationGuard, sql_pool};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "accounts")]
    struct Account {
        #[model(id)]
        id: uuid::Uuid,
        #[model(encrypted = "pii")]
        token: SecretString,
    }

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "ledgers", no_from_row)]
    #[expect(dead_code, reason = "only what the derive says of it is read")]
    struct Ledger {
        #[model(id)]
        id: uuid::Uuid,
        #[model(encrypted = "pii")]
        memo: SecretString,
    }

    fn keys() -> SharedKeyManager {
        unimplemented!("never run")
    }

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        sql = (sql_pool(), [Account, Ledger]),
        keys = keys(),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}

mod sql_only {
    use super::{MigrationGuard, sql_pool};

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        sql = (sql_pool(), []),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}

mod offline_only {
    use super::{MigrationGuard, offline_db};

    fundamental_macros::migrate_main! {
        app = "probe",
        migrations_dir = "migrations",
        guard = MigrationGuard::unenforced(),
        offline = (offline_db(), []),
    }

    #[test]
    fn expands() {
        let main: fn() -> std::process::ExitCode = main;
        assert!(!format!("{main:p}").is_empty());
    }
}
