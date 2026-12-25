//! What every TypeDB backend owes [`MigrateRunner`]'s TypeDB commands, on the path an app's
//! migrate binary takes: files generated from the models are applied, status and check report
//! them, a model no file makes fails the check, and applying again runs nothing.
//!
//! Each body takes a pool on an empty database of its own. A test binary supplies the pool
//! and lists the cases once, with [`runner_cases`].

use std::path::Path;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::{AttributeType, Cardinality, EntityType, Owns, ValueType};
use fundamental_db::migration::{MigrationConfig, MigrationError, MigrationGuard};
use fundamental_db_migrator::{MigrateRunner, TypeqlStatus, TypeqlStatusEntry};
use fundamental_typeql::TypeqlPool;
use fundamental_typeql::migration::TypeqlSchema;
use tempfile::TempDir;

const fn attribute(label: &'static str, value: ValueType) -> AttributeType {
    AttributeType {
        label,
        sub: None,
        is_abstract: false,
        value,
        constraints: &[],
        independent: false,
    }
}

const fn owns(attribute: &'static str, cardinality: Cardinality, key: bool) -> Owns {
    Owns {
        attribute,
        cardinality,
        key,
        unique: key,
        constraints: &[],
    }
}

const fn person(owns: &'static [Owns]) -> EntityType {
    EntityType {
        label: "person",
        sub: None,
        is_abstract: false,
        owns,
        plays: &[],
    }
}

/// The models as first written: a person with a key and nicknames.
fn people() -> TypeqlSchema {
    const OWNED: &[Owns] = &[
        owns("pid", Cardinality::ONE, true),
        owns("nick", Cardinality::MANY, false),
    ];
    TypeqlSchema::new()
        .attribute_type(attribute("pid", ValueType::String))
        .attribute_type(attribute("nick", ValueType::String))
        .entity_type(person(OWNED))
}

/// The models after a change: a person also has an optional age.
fn people_with_an_age() -> TypeqlSchema {
    const OWNED: &[Owns] = &[
        owns("pid", Cardinality::ONE, true),
        owns("nick", Cardinality::MANY, false),
        owns("age", Cardinality::OPTIONAL, false),
    ];
    TypeqlSchema::new()
        .attribute_type(attribute("pid", ValueType::String))
        .attribute_type(attribute("nick", ValueType::String))
        .attribute_type(attribute("age", ValueType::Integer))
        .entity_type(person(OWNED))
}

/// The runner a migrate binary builds from `migrate_main!`'s `typeql = (<conn>, <schema fn>)`.
fn runner(dir: &Path, schema: fn() -> TypeqlSchema) -> MigrateRunner {
    MigrateRunner::new(
        MigrationConfig {
            migrations_dir: dir.to_path_buf(),
            environment: "test".to_owned(),
            is_protected: false,
        },
        MigrationGuard::unenforced(),
    )
    .typeql_schema(schema())
}

/// What `fun migrate generate <name>` has the crate's migration test do.
fn generate(runner: &MigrateRunner, name: &str) {
    runner
        .typeql_migrations()
        .expect("models")
        .generate(name)
        .expect("generated")
        .expect("something to write");
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! runner_cases {
    ($with_pool:path) => {
        $crate::typeql_runner::runner_cases! {
            @each $with_pool;
            generated_files_are_applied_once_and_status_and_check_agree,
            a_changed_model_fails_the_check_until_its_file_is_generated_and_applied,
            an_applied_file_edited_since_is_shown_changed_and_refused_by_apply,
        }

        #[test]
        fn resolve_and_verify_answer_for_typedb_without_touching_the_database() {
            $crate::typeql_runner::resolve_and_verify_answer_for_typedb_without_touching_the_database();
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::typeql_runner::$case).await;
            }
        )*
    };
}
pub(crate) use runner_cases;

pub async fn generated_files_are_applied_once_and_status_and_check_agree(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let runner = runner(dir.path(), people);
    generate(&runner, "init");
    assert!(dir.path().join("typeql/0001_init.up.tql").is_file());
    assert!(dir.path().join("schema.tql").is_file());

    init_is_pending_and_fails_the_check(&runner, pool).await;

    let applied = runner.apply_typeql(pool).await.expect("applied");
    assert_eq!(applied, ["0001_init"]);

    let after = init_is_applied_under_its_checksum(&runner, pool).await;

    let check = runner.check_typeql(pool).await.expect("check");
    assert!(!check.has_unapplied());
    assert!(check.drift.is_empty(), "{}", check.summary());

    let again = runner.apply_typeql(pool).await.expect("applied again");
    assert!(again.is_empty(), "{again:?}");
    let unchanged = runner.status_typeql(pool).await.expect("status");
    assert_eq!(unchanged, after);
}

/// Before it is applied, `0001_init` is pending and the check names it.
async fn init_is_pending_and_fails_the_check(runner: &MigrateRunner, pool: &TypeqlPool) {
    let before = runner.status_typeql(pool).await.expect("status");
    assert_eq!(before.pending(), ["0001_init"]);
    let unapplied = runner.check_typeql(pool).await.expect_err("not applied");
    assert_eq!(unapplied.error_code(), "MIGRATE_008");
    assert!(
        matches!(&unapplied, MigrationError::UnappliedMigrations { names, .. } if names == &["0001_init"]),
        "{unapplied:?}"
    );
}

/// Once applied, the status shows `0001_init` under its file's checksum, and the ledger
/// names it. Answers that status.
async fn init_is_applied_under_its_checksum(
    runner: &MigrateRunner,
    pool: &TypeqlPool,
) -> TypeqlStatus {
    let after = runner.status_typeql(pool).await.expect("status");
    assert!(after.pending().is_empty(), "{after}");
    let file = &runner
        .typeql_migrations()
        .expect("models")
        .files()
        .expect("files")[0];
    assert!(
        matches!(
            &after.entries()[0],
            TypeqlStatusEntry::Applied { name, checksum, on_disk: true, .. }
                if name == "0001_init" && checksum == file.checksum()
        ),
        "{after:?}"
    );
    let line = after.to_string();
    assert!(line.starts_with("  0001_init   applied 20"), "{line}");
    assert!(line.trim_end().ends_with(&file.checksum()[..12]), "{line}");
    assert_eq!(
        runner.applied_typeql(pool).await.expect("ledger"),
        ["0001_init"]
    );
    after
}

pub async fn a_changed_model_fails_the_check_until_its_file_is_generated_and_applied(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let first = runner(dir.path(), people);
    generate(&first, "init");
    first.apply_typeql(pool).await.expect("applied");

    let changed = runner(dir.path(), people_with_an_age);
    the_check_asks_for_a_file(&changed, pool).await;

    generate(&changed, "age");
    let unapplied = changed.check_typeql(pool).await.expect_err("not applied");
    assert!(
        matches!(&unapplied, MigrationError::UnappliedMigrations { names, .. } if names == &["0002_age"]),
        "{unapplied:?}"
    );
    assert!(
        unapplied.to_string().contains("drift finding(s)"),
        "{unapplied}"
    );
    let status = changed.status_typeql(pool).await.expect("status");
    assert_eq!(status.pending(), ["0002_age"]);
    assert!(
        status.to_string().ends_with("  0002_age    pending\n"),
        "{status}"
    );

    assert_eq!(
        changed.apply_typeql(pool).await.expect("applied"),
        ["0002_age"]
    );
    let check = changed.check_typeql(pool).await.expect("check");
    assert_eq!(
        check.summary(),
        "every migration on disk is applied; the database's schema is what the models declare"
    );
}

/// With no file for the changed model, the check refuses and says what to generate.
async fn the_check_asks_for_a_file(changed: &MigrateRunner, pool: &TypeqlPool) {
    let pending = changed.check_typeql(pool).await.expect_err("no file yet");
    assert_eq!(pending.error_code(), "TYPEQL_MIG_005");
    assert_eq!(pending.http_status_code(), 409);
    let statements = pending.developer_message().expect("the statements");
    assert!(statements.contains("fun migrate generate"), "{statements}");
    assert!(statements.contains("age"), "{statements}");
}

pub async fn an_applied_file_edited_since_is_shown_changed_and_refused_by_apply(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let runner = runner(dir.path(), people);
    generate(&runner, "init");
    runner.apply_typeql(pool).await.expect("applied");
    let path = dir.path().join("typeql/0001_init.up.tql");
    let text = std::fs::read_to_string(&path).expect("the file");
    std::fs::write(
        &path,
        format!("{text}\ndefine attribute extra, value string;\n"),
    )
    .expect("edited");

    let status = runner.status_typeql(pool).await.expect("status");
    assert!(
        matches!(&status.entries()[0], TypeqlStatusEntry::Changed { name, .. } if name == "0001_init"),
        "{status:?}"
    );
    assert!(
        status.to_string().contains("the file changed since"),
        "{status}"
    );
    let refused = runner.apply_typeql(pool).await.expect_err("an edited file");
    assert_eq!(refused.error_code(), "TYPEQL_MIG_009");
}

pub fn resolve_and_verify_answer_for_typedb_without_touching_the_database() {
    let dir = TempDir::new().expect("a directory");
    let runner = runner(dir.path(), people);
    generate(&runner, "init");

    let refused = runner.resolve_typeql("0001_init").expect_err("refused");
    assert_eq!(refused.error_code(), "MIGRATE_TYPEQL_002");
    runner
        .resolve_typeql("0001_other")
        .expect("left to the caller");
    assert!(
        runner
            .verify_typeql()
            .expect("verified")
            .contains("1 migration file(s) agree")
    );
}
