//! `MigrateRunner::apply_memory`: an app's own set list, applied with no engine to reach.
//! Tested here because the migrator's own tests are store-backed and left out of the default run.

use fundamental_core::Error as _;
use fundamental_db::migration::{
    EmbeddedMigration, EmbeddedMigrations, Lints, MigrationConfig, MigrationGuard,
};
use fundamental_db_migrator::MigrateRunner;
use fundamental_sql_memory::MemoryDatabase;
use tempfile::TempDir;

static FIRST: [EmbeddedMigration; 1] = [EmbeddedMigration::new(
    "0001_gadgets",
    "-- A comment first.\nCREATE TABLE IF NOT EXISTS gadgets (id UUID NOT NULL, \
     PRIMARY KEY (id HASH));",
)];

static FIRST_SET: EmbeddedMigrations = EmbeddedMigrations::sql("acme_gadgets", &FIRST, &[]);

static FIRST_EDITED: [EmbeddedMigration; 1] = [EmbeddedMigration::new(
    "0001_gadgets",
    "CREATE TABLE IF NOT EXISTS gadgets (id UUID, PRIMARY KEY (id HASH));",
)];

static FIRST_SET_EDITED: EmbeddedMigrations =
    EmbeddedMigrations::sql("acme_gadgets", &FIRST_EDITED, &[]);

static SECOND: [EmbeddedMigration; 1] = [EmbeddedMigration::new(
    "0001_widgets",
    "CREATE TABLE IF NOT EXISTS widgets (id UUID NOT NULL, PRIMARY KEY (id HASH));",
)];

static SECOND_SET: EmbeddedMigrations = EmbeddedMigrations::sql("acme_widgets", &SECOND, &[]);

fn runner(dir: &TempDir) -> MigrateRunner {
    MigrateRunner::new(
        MigrationConfig {
            migrations_dir: dir.path().to_path_buf(),
            environment: "test".to_owned(),
            is_protected: false,
        },
        MigrationGuard::new(1_000, Lints::default(), &[]),
    )
}

/// Writes `sql` as the app directory's migration `name`.
fn app_migration(dir: &TempDir, name: &str, sql: &str) {
    std::fs::create_dir_all(dir.path().join("sql")).expect("migration dir");
    std::fs::write(dir.path().join(format!("sql/{name}.up.sql")), sql).expect("write migration");
}

#[test]
fn every_set_is_applied_in_order_and_leaves_its_tables() {
    let dir = TempDir::new().expect("temp dir");
    app_migration(
        &dir,
        "0001_notes",
        "CREATE TABLE notes (id UUID NOT NULL, PRIMARY KEY (id HASH));",
    );
    let database = MemoryDatabase::new();
    let runner = runner(&dir)
        .with_embedded(&FIRST_SET)
        .with_embedded(&SECOND_SET);

    let applied = runner.apply_memory(&database).expect("apply");

    let expected = [
        "acme_gadgets/0001_gadgets",
        "acme_widgets/0001_widgets",
        "0001_notes",
    ];
    assert_eq!(applied, expected);
    assert_eq!(database.applied_migrations(), expected);
    assert_eq!(database.tables(), ["gadgets", "notes", "widgets"]);
}

#[test]
fn a_second_apply_changes_nothing() {
    let dir = TempDir::new().expect("temp dir");
    let database = MemoryDatabase::new();
    let runner = runner(&dir).with_embedded(&FIRST_SET);
    runner.apply_memory(&database).expect("apply");

    let again = runner.apply_memory(&database).expect("re-apply");

    assert!(again.is_empty(), "got {again:?}");
    assert_eq!(database.applied_migrations(), ["acme_gadgets/0001_gadgets"]);
    assert_eq!(database.tables(), ["gadgets"]);
}

#[test]
fn an_edited_applied_migration_is_refused_and_nothing_else_applies() {
    let dir = TempDir::new().expect("temp dir");
    let database = MemoryDatabase::new();
    runner(&dir)
        .with_embedded(&FIRST_SET)
        .apply_memory(&database)
        .expect("the original applies");

    let error = runner(&dir)
        .with_embedded(&SECOND_SET)
        .with_embedded(&FIRST_SET_EDITED)
        .apply_memory(&database)
        .expect_err("an edited applied migration is refused");

    assert_eq!(error.error_code(), "SQL_013", "got {error:?}");
    assert_eq!(database.tables(), ["gadgets"]);
}

#[test]
fn what_the_guard_refuses_applies_nothing() {
    let dir = TempDir::new().expect("temp dir");
    app_migration(&dir, "0001_drop_gadgets", "DROP TABLE gadgets;");
    let database = MemoryDatabase::new();

    runner(&dir)
        .with_embedded(&FIRST_SET)
        .apply_memory(&database)
        .expect_err("the guard refuses a drop no set declares");

    assert!(database.applied_migrations().is_empty());
    assert!(database.tables().is_empty());
}
