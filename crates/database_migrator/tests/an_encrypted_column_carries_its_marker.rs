//! An encrypted YSQL column carries its marker, the check only an envelope passes: the engine
//! enforces it, a deployment from before markers gains it by its next migration, and a plain
//! column becomes encrypted by a new column and a move; requires Docker.

#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;
use std::sync::Arc;

use fundamental_core::model::SqlDb;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::migration::generate::{Snapshot, next_statements};
use fundamental_db::migration::{
    EmbeddedMigration, EmbeddedMigrations, Lints, MigrationConfig, MigrationGuard, ModelSchema,
    SchemaDrift, TableSchema,
};
use fundamental_db::{KeyedRepository, Repository, ResealOptions};
use fundamental_db_migrator::MigrateRunner;
use fundamental_encryption::{EncryptionAlgorithm, KeyManager, KeyManagerBuilder};
use fundamental_macros::Model;
use fundamental_sql::SqlPool;
use fundamental_test_containers::sql::SqlSchema;
use tempfile::TempDir;
use uuid::Uuid;

/// An account whose token is encrypted.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "accounts")]
struct Account {
    #[model(id, shard = hash)]
    id: Uuid,
    #[model(encrypted = "pii")]
    token: SecretString,
}

/// A customer as first stored: the number in plain text.
mod plain {
    use super::{Model, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "customers")]
    pub struct Customer {
        #[model(id, shard = hash)]
        pub id: Uuid,
        pub ssn: String,
    }
}

/// The customer changed in place, which no migration is generated for.
mod in_place {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "customers")]
    pub struct Customer {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii")]
        pub ssn: SecretString,
    }
}

/// The customer with the encrypted column beside the plain one, while values move. The plain
/// column is `unbound`: a ciphertext is sealed to every bound column of its row, and one
/// sealed to a column that is then retired would never open again.
mod beside {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "customers")]
    pub struct Customer {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(unbound)]
        pub ssn: String,
        #[model(encrypted = "pii")]
        pub sealed_ssn: Option<SecretString>,
    }
}

/// The customer once the plain column is retired.
mod sealed {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "customers", retired(columns = ["ssn"]))]
    pub struct Customer {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii")]
        pub sealed_ssn: Option<SecretString>,
    }
}

fn keys() -> KeyManagerBuilder {
    KeyManager::builder().with_local_key("pii", &[1; 32])
}

fn with_keys(schema: &SqlSchema, keys: KeyManagerBuilder) -> SqlPool {
    let keys = Arc::new(keys.build().expect("a key manager"));
    schema.pool().clone().with_key_manager(keys)
}

fn runner(dir: &Path) -> MigrateRunner {
    MigrateRunner::new(
        MigrationConfig {
            migrations_dir: dir.to_path_buf(),
            environment: "test".to_string(),
            is_protected: false,
        },
        MigrationGuard::new(1_000, Lints::default(), &[]),
    )
}

fn snapshot<M: ModelSchema<SqlDb>>() -> Snapshot {
    let tables: [TableSchema; 1] = [M::table_schema()];
    Snapshot::of(&tables, None)
}

/// What a snapshot written before markers holds of `M`.
fn unmarked<M: ModelSchema<SqlDb>>() -> Snapshot {
    let mut written = snapshot::<M>();
    written.marks_encrypted = false;
    for table in written.tables.values_mut() {
        table.checks.clear();
    }
    written
}

/// Writes the migration the generator makes from `before` to `models` as `name`.
fn generate(dir: &Path, name: &str, before: &Snapshot, models: &Snapshot) -> String {
    let statements = next_statements(before, models, &Lints::default()).expect("generated");
    let text = statements.join("\n\n");
    std::fs::create_dir_all(dir.join("sql")).expect("migration dir");
    std::fs::write(dir.join(format!("sql/{name}.up.sql")), &text).expect("write migration");
    text
}

fn account(token: &str) -> Account {
    Account {
        id: Uuid::new_v4(),
        token: Secret::new(token.to_owned()),
    }
}

async fn drift_of(runner: &MigrateRunner, pool: &SqlPool) -> Vec<SchemaDrift> {
    runner.check_sql(pool).await.expect("checked").drift
}

#[tokio::test]
async fn the_database_takes_only_an_envelope_in_an_encrypted_column() {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let pool = with_keys(&schema, keys());
    let tmp = TempDir::new().expect("temp dir");
    let created = generate(
        tmp.path(),
        "0001_accounts",
        &Snapshot::default(),
        &snapshot::<Account>(),
    );
    assert!(
        created.contains("CONSTRAINT fundamental_sealed_token CHECK (token ~ '"),
        "{created}"
    );
    let runner = runner(tmp.path()).sql_model::<Account>();
    runner.apply_sql(&pool).await.expect("applied");
    let drift = drift_of(&runner, &pool).await;
    assert!(
        drift.is_empty(),
        "the marker reads back as declared: {drift:#?}"
    );

    let stored = account("tok-a");
    let accounts = pool.repository::<Account>();
    accounts
        .insert(&stored)
        .await
        .expect("an envelope is stored");
    let found = accounts.find(&stored.id).await.expect("read");
    assert_eq!(found.expect("the row").token.expose(), "tok-a");

    let plain = format!(
        "UPDATE accounts SET token = 'tok-a' WHERE id = '{}'",
        stored.id
    );
    let refused = pool
        .execute(&plain)
        .await
        .expect_err("plain text is refused");
    assert!(
        format!("{refused:?}").contains("fundamental_sealed_token"),
        "{refused:?}"
    );
    let found = accounts.find(&stored.id).await.expect("read");
    assert_eq!(found.expect("the row").token.expose(), "tok-a");
}

#[tokio::test]
async fn a_reseal_rewrites_what_the_marker_guards() {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let tmp = TempDir::new().expect("temp dir");
    generate(
        tmp.path(),
        "0001_accounts",
        &Snapshot::default(),
        &snapshot::<Account>(),
    );
    let first = with_keys(&schema, keys());
    let runner = runner(tmp.path()).sql_model::<Account>();
    runner.apply_sql(&first).await.expect("applied");
    let stored = [account("tok-a"), account("tok-b")];
    for account in &stored {
        let inserted = first.repository::<Account>().insert(account).await;
        inserted.expect("stored");
    }

    let algorithm = EncryptionAlgorithm::default();
    let rotated = with_keys(
        &schema,
        keys().with_key_version("pii", 2, &[3; 32], algorithm),
    );
    let accounts = rotated.repository::<Account>();
    assert_eq!(accounts.stale().await.expect("counted"), 2);
    let report = accounts.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(report.rewritten(), 2, "{report:?}");
    assert_eq!(accounts.stale().await.expect("counted"), 0);
    for account in &stored {
        let found = accounts.find(&account.id).await.expect("read");
        let found = found.expect("the row");
        assert_eq!(found.token.expose(), account.token.expose());
    }
}

/// The table as a migration from before markers made it.
const BEFORE_MARKERS: &str =
    "CREATE TABLE accounts (id UUID NOT NULL, token TEXT NOT NULL, PRIMARY KEY (id HASH));";

async fn before_markers(tmp: &TempDir) -> (SqlSchema, SqlPool, MigrateRunner, Account) {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let pool = with_keys(&schema, keys());
    std::fs::create_dir_all(tmp.path().join("sql")).expect("migration dir");
    std::fs::write(tmp.path().join("sql/0001_accounts.up.sql"), BEFORE_MARKERS)
        .expect("write migration");
    let runner = runner(tmp.path()).sql_model::<Account>();
    runner.apply_sql(&pool).await.expect("applied");
    let stored = account("tok-a");
    let inserted = pool.repository::<Account>().insert(&stored).await;
    inserted.expect("an app that has not marked its columns still writes");
    (schema, pool, runner, stored)
}

#[tokio::test]
async fn a_deployment_from_before_markers_gains_them_by_its_next_migration() {
    let tmp = TempDir::new().expect("temp dir");
    let (_schema, pool, runner, stored) = before_markers(&tmp).await;

    let drift = drift_of(&runner, &pool).await;
    assert_eq!(drift.len(), 1, "{drift:#?}");
    assert!(
        drift[0].description.contains(
            "Encrypted column 'token' of 'accounts' lacks its marker; give it with `ALTER TABLE \
             accounts ADD CONSTRAINT fundamental_sealed_token CHECK (token ~ '"
        ),
        "{}",
        drift[0].description
    );

    let marking = generate(
        tmp.path(),
        "0002_mark_encrypted",
        &unmarked::<Account>(),
        &snapshot::<Account>(),
    );
    assert!(marking.starts_with("-- token is encrypted"), "{marking}");
    let applied = runner
        .apply_sql(&pool)
        .await
        .expect("every stored value is an envelope");
    assert_eq!(applied.len(), 1);
    let drift = drift_of(&runner, &pool).await;
    assert!(drift.is_empty(), "{drift:#?}");

    let accounts = pool.repository::<Account>();
    let found = accounts.find(&stored.id).await.expect("read");
    assert_eq!(found.expect("the row").token.expose(), "tok-a");
    accounts.insert(&account("tok-b")).await.expect("stored");
}

#[tokio::test]
async fn the_marker_is_refused_while_a_stored_value_is_no_envelope() {
    let tmp = TempDir::new().expect("temp dir");
    let (_schema, pool, runner, stored) = before_markers(&tmp).await;
    let plain = format!(
        "UPDATE accounts SET token = 'tok-a' WHERE id = '{}'",
        stored.id
    );
    pool.execute(&plain)
        .await
        .expect("nothing guards the column yet");
    generate(
        tmp.path(),
        "0002_mark_encrypted",
        &unmarked::<Account>(),
        &snapshot::<Account>(),
    );

    let refused = runner.apply_sql(&pool).await.expect_err("refused");

    assert!(
        format!("{refused:?}").contains("fundamental_sealed_token"),
        "{refused:?}"
    );
    // The engine asks the first write after a refused `ALTER TABLE` to run again.
    let unguarded = "UPDATE accounts SET token = 'still plain'";
    let mut written = pool.execute(unguarded).await;
    for _ in 0..5 {
        if written.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        written = pool.execute(unguarded).await;
    }
    written.expect("the marker was not added");
}

/// The customers' migrations as their owner embeds them: `files` so far, and the models now.
fn embedded(
    files: &[(&'static str, &str)],
    tables: &'static [fn() -> TableSchema],
) -> &'static EmbeddedMigrations {
    let files: Vec<EmbeddedMigration> = files
        .iter()
        .map(|(name, up)| {
            EmbeddedMigration::new(name, Box::leak((*up).to_owned().into_boxed_str()))
        })
        .collect();
    let set = EmbeddedMigrations::sql("customers", Box::leak(files.into_boxed_slice()), tables);
    Box::leak(Box::new(set))
}

/// The statements from `before` to `models`, as one migration file.
fn generated(before: &Snapshot, models: &Snapshot) -> String {
    let statements = next_statements(before, models, &Lints::default()).expect("generated");
    statements.join("\n\n")
}

static PLAIN: [fn() -> TableSchema; 1] = [<plain::Customer as ModelSchema<SqlDb>>::table_schema];
static BESIDE: [fn() -> TableSchema; 1] = [<beside::Customer as ModelSchema<SqlDb>>::table_schema];
static SEALED: [fn() -> TableSchema; 1] = [<sealed::Customer as ModelSchema<SqlDb>>::table_schema];

#[tokio::test]
async fn a_plain_column_becomes_encrypted_by_a_new_column_and_a_move() {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let pool = with_keys(&schema, keys());
    let tmp = TempDir::new().expect("temp dir");
    std::fs::create_dir_all(tmp.path().join("sql")).expect("migration dir");
    let first = snapshot::<plain::Customer>();
    let created = generated(&Snapshot::default(), &first);
    let at_first =
        runner(tmp.path()).with_embedded(embedded(&[("0001_customers", &created)], &PLAIN));
    at_first.apply_sql(&pool).await.expect("applied");
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    for (id, ssn) in ids.iter().zip(["078-05-1120", "219-09-9999"]) {
        let customer = plain::Customer {
            id: *id,
            ssn: ssn.to_owned(),
        };
        let inserted = pool.repository::<plain::Customer>().insert(&customer).await;
        inserted.expect("stored");
    }

    // The column changed in place is refused before anything is written.
    let lints = Lints::default();
    let refused = next_statements(&first, &snapshot::<in_place::Customer>(), &lints);
    let refused = refused.expect_err("refused");
    assert!(refused.iter().all(|change| change.resealed), "{refused:?}");

    // The encrypted column is added beside the plain one.
    let second = snapshot::<beside::Customer>();
    let added = generated(&first, &second);
    assert!(
        added.starts_with(
            "ALTER TABLE customers ADD COLUMN IF NOT EXISTS sealed_ssn TEXT CONSTRAINT \
             fundamental_sealed_sealed_ssn CHECK (sealed_ssn ~ '"
        ),
        "{added}"
    );
    let files = [
        ("0001_customers", created.as_str()),
        ("0002_sealed_ssn", added.as_str()),
    ];
    let moving = runner(tmp.path()).with_embedded(embedded(&files, &BESIDE));
    moving.apply_sql(&pool).await.expect("applied");

    // Each value moves through a repository, which seals it to its row.
    let customers = pool.repository::<beside::Customer>();
    for id in &ids {
        let mut customer = customers.find(id).await.expect("read").expect("the row");
        customer.sealed_ssn = Some(Secret::new(customer.ssn.clone()));
        customers.update(&customer).await.expect("moved");
    }

    // The plain column is retired.
    let third = snapshot::<sealed::Customer>();
    let retired = generated(&second, &third);
    assert_eq!(retired, "ALTER TABLE customers DROP COLUMN IF EXISTS ssn;");
    let files = [files[0], files[1], ("0003_ssn_retired", retired.as_str())];
    let at_last = runner(tmp.path()).with_embedded(embedded(&files, &SEALED));
    at_last.apply_sql(&pool).await.expect("applied");
    let drift = drift_of(&at_last, &pool).await;
    assert!(drift.is_empty(), "{drift:#?}");

    let customers = pool.repository::<sealed::Customer>();
    let mut read = Vec::new();
    for id in &ids {
        let customer = customers.find(id).await.expect("read").expect("the row");
        read.push(customer.sealed_ssn.expect("moved").expose().clone());
    }
    assert_eq!(read, ["078-05-1120", "219-09-9999"]);
}
