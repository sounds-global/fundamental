//! A stored YSQL text column is sealed where it is, and unsealed where it is, over three
//! deploys: a transitional field that reads either form, a helper that moves the stored
//! values, and a migration that refuses while one is left; requires Docker.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;
use std::time::Duration;

use fundamental_core::model::SqlDb;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::migration::generate::{Snapshot, next_statements};
use fundamental_db::migration::{
    EmbeddedMigration, EmbeddedMigrations, Lints, MigrationConfig, MigrationGuard, ModelSchema,
    TableSchema,
};
use fundamental_db::{
    DatabaseError, IsolationLevel, KeyedRepository, Repository, RepositoryTransaction as _,
    ResealOptions,
};
use fundamental_db_migrator::MigrateRunner;
use fundamental_encryption::KeyManager;
use fundamental_macros::Model;
use fundamental_sql::SqlPool;
use fundamental_test_containers::sql::SqlSchema;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::sleep;
use uuid::Uuid;

/// The member as first stored: the address in plain text.
mod plain {
    use super::{Model, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        pub email: String,
    }
}

/// The first deploy of a sealing: reads either form, writes envelopes, changes no schema.
mod sealing {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii", sealing)]
        pub email: SecretString,
    }
}

/// The last deploy of a sealing, and an encrypted column like any other from then on.
mod sealed {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii", sealed_in_place)]
        pub email: SecretString,
    }
}

/// The first deploy of an unsealing: reads either form, writes plain, drops the marker.
mod unsealing {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii", unsealing)]
        pub email: SecretString,
    }
}

/// The last deploy of an unsealing: a plain field again.
mod unsealed {
    use super::{Model, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(unsealed_in_place)]
        pub email: String,
    }
}

static PLAIN: [fn() -> TableSchema; 1] = [<plain::Member as ModelSchema<SqlDb>>::table_schema];
static SEALING: [fn() -> TableSchema; 1] = [<sealing::Member as ModelSchema<SqlDb>>::table_schema];
static SEALED: [fn() -> TableSchema; 1] = [<sealed::Member as ModelSchema<SqlDb>>::table_schema];
static UNSEALING: [fn() -> TableSchema; 1] =
    [<unsealing::Member as ModelSchema<SqlDb>>::table_schema];
static UNSEALED: [fn() -> TableSchema; 1] =
    [<unsealed::Member as ModelSchema<SqlDb>>::table_schema];

type Tables = &'static [fn() -> TableSchema];

fn snapshot(tables: Tables) -> Snapshot {
    let tables: Vec<TableSchema> = tables.iter().map(|table| table()).collect();
    Snapshot::of(&tables, None)
}

/// The migration the generator writes when the models go from `before` to `models`.
fn generated(before: Tables, models: Tables) -> String {
    let statements = next_statements(&snapshot(before), &snapshot(models), &Lints::default());
    statements.expect("generated").join("\n\n")
}

/// A database whose migrations are `files`, as the owner of `tables` embeds them.
struct Deployed {
    schema: SqlSchema,
    pool: SqlPool,
    dir: TempDir,
    files: Vec<(&'static str, String)>,
}

impl Deployed {
    /// A database at the models `tables`, made by their first migration.
    async fn at(tables: Tables) -> Self {
        let schema = SqlSchema::mint().await.expect("a test schema");
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let keys = Arc::new(keys.build().expect("a key manager"));
        let pool = schema.pool().clone().with_key_manager(keys);
        let dir = TempDir::new().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("sql")).expect("migration dir");
        let mut deployed = Self {
            schema,
            pool,
            dir,
            files: Vec::new(),
        };
        let created = generated(&[], tables);
        deployed.apply("0001_members", created, tables).await;
        deployed
    }

    fn runner(&self, tables: Tables) -> MigrateRunner {
        let files: Vec<EmbeddedMigration> = self
            .files
            .iter()
            .map(|(name, up)| EmbeddedMigration::new(name, Box::leak(up.clone().into_boxed_str())))
            .collect();
        let set = EmbeddedMigrations::sql("members", Box::leak(files.into_boxed_slice()), tables);
        MigrateRunner::new(
            MigrationConfig {
                migrations_dir: self.dir.path().to_path_buf(),
                environment: "test".to_string(),
                is_protected: false,
            },
            MigrationGuard::new(1_000, Lints::default(), &[]),
        )
        .with_embedded(Box::leak(Box::new(set)))
    }

    /// Applies `up` as the next migration of the models `tables`.
    async fn apply(&mut self, name: &'static str, up: String, tables: Tables) {
        let applied = self.try_apply(name, up, tables).await;
        applied.expect("applied");
    }

    /// Applies `up` as the next migration, and says how the database refused it.
    async fn try_apply(
        &mut self,
        name: &'static str,
        up: String,
        tables: Tables,
    ) -> Result<(), String> {
        self.files.push((name, up));
        let applied = self.runner(tables).apply_sql(&self.pool).await;
        applied.map(|_| ()).map_err(|error| format!("{error:?}"))
    }

    async fn drift(&self, tables: Tables) -> Vec<String> {
        let check = self.runner(tables).check_sql(&self.pool).await;
        let drift = check.expect("checked").drift;
        drift.into_iter().map(|drift| drift.description).collect()
    }

    /// What the column holds for `id`, as it is stored.
    async fn stored(&self, id: Uuid) -> String {
        let read = format!("SELECT email FROM members WHERE id = '{id}'");
        let row = self.schema.pool().fetch_one(&read).await.expect("the row");
        fundamental_sql::sqlx::Row::try_get(&row, "email").expect("a stored value")
    }

    /// `count` members stored by code that knows the column as plain text.
    async fn plain_members(&self, count: usize) -> Vec<Uuid> {
        let mut ids = Vec::new();
        for at in 0..count {
            let member = plain::Member {
                id: Uuid::new_v4(),
                email: format!("member-{at}@example.com"),
            };
            let members = self.pool.repository::<plain::Member>();
            members.insert(&member).await.expect("stored");
            ids.push(member.id);
        }
        ids
    }
}

fn is_envelope(stored: &str) -> bool {
    stored.starts_with("{\"ciphertext\":\"")
}

#[tokio::test]
async fn a_plain_column_is_sealed_where_it_is_over_three_deploys() {
    let mut deployed = Deployed::at(&PLAIN).await;
    let ids = deployed.plain_members(5).await;

    // Deploy one: the field is `sealing`. No migration; it reads what is there and seals
    // what it writes.
    assert_eq!(generated(&PLAIN, &SEALING), "");
    let members = deployed.pool.repository::<sealing::Member>();
    let first = members.find(&ids[0]).await.expect("read").expect("the row");
    assert_eq!(first.email.expose(), "member-0@example.com");
    members.update(&first).await.expect("written");
    assert!(is_envelope(&deployed.stored(ids[0]).await));
    let newcomer = sealing::Member {
        id: Uuid::new_v4(),
        email: Secret::new("newcomer@example.com".to_owned()),
    };
    members.insert(&newcomer).await.expect("stored");
    assert!(is_envelope(&deployed.stored(newcomer.id).await));
    let read = members.find(&newcomer.id).await.expect("read");
    assert_eq!(
        read.expect("the row").email.expose(),
        "newcomer@example.com"
    );

    // Deploy two: the stored values are sealed, two rows a batch.
    assert_eq!(members.unsealed().await.expect("counted"), 4);
    let options = ResealOptions::new().with_batch_size(3);
    let report = members.seal_stored(&options).await.expect("sealed");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (4, 0, 0), "{report:?}");
    assert!(report.complete() && report.batches() == 2, "{report:?}");
    assert_eq!(members.unsealed().await.expect("counted"), 0);
    let again = members.seal_stored(&options).await.expect("sealed");
    assert_eq!((again.rewritten(), again.batches()), (0, 0), "{again:?}");

    // Deploy three: the column gains its marker, and is encrypted like any other.
    let marking = generated(&SEALING, &SEALED);
    deployed.apply("0002_email_sealed", marking, &SEALED).await;
    assert_eq!(deployed.drift(&SEALED).await, Vec::<String>::new());
    let members = deployed.pool.repository::<sealed::Member>();
    for (at, id) in ids.iter().enumerate() {
        let member = members.find(id).await.expect("read").expect("the row");
        assert_eq!(member.email.expose(), &format!("member-{at}@example.com"));
    }
    let plain = "UPDATE members SET email = 'plain@example.com'";
    let refused = deployed.pool.execute(plain).await.expect_err("refused");
    assert!(format!("{refused:?}").contains("fundamental_sealed_email"));
    assert_eq!(generated(&SEALED, &SEALED), "", "the declaration stays");
}

#[tokio::test]
async fn the_marker_step_says_what_to_run_while_a_plain_value_remains() {
    let mut deployed = Deployed::at(&PLAIN).await;
    deployed.plain_members(2).await;
    let members = deployed.pool.repository::<sealing::Member>();
    let sealed = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(sealed.expect("sealed").rewritten(), 2);
    // Code from before the first deploy is still running, and writes a plain value.
    deployed.plain_members(1).await;
    assert_eq!(members.unsealed().await.expect("counted"), 1);

    let marking = generated(&SEALING, &SEALED);
    let refused = deployed.try_apply("0002_email_sealed", marking, &SEALED);
    let refused = refused.await.expect_err("refused");

    assert!(
        refused.contains(
            "MIGRATE_026: members.email still holds plain values. Seal them with seal_stored"
        ),
        "{refused}"
    );
    // The repository of the last deploy seals what is left, too.
    let members = deployed.pool.repository::<sealed::Member>();
    assert_eq!(members.unsealed().await.expect("counted"), 1);
    let sealed = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(sealed.expect("sealed").rewritten(), 1);
    assert_eq!(members.unsealed().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_run_that_stops_goes_on_where_it_stopped() {
    let deployed = Deployed::at(&PLAIN).await;
    deployed.plain_members(5).await;
    let members = deployed.pool.repository::<sealing::Member>();

    let one_batch = ResealOptions::new().with_batch_size(2).with_max_batches(1);
    let stopped = members.seal_stored(&one_batch).await.expect("sealed");

    assert_eq!((stopped.rewritten(), stopped.complete()), (2, false));
    assert_eq!(members.unsealed().await.expect("counted"), 3);
    let rest = members.seal_stored(&ResealOptions::new()).await;
    let rest = rest.expect("sealed");
    assert_eq!((rest.rewritten(), rest.complete()), (3, true), "{rest:?}");
    assert_eq!(members.unsealed().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_row_another_transaction_changes_first_is_left_to_that_write() {
    let deployed = Deployed::at(&PLAIN).await;
    let ids = deployed.plain_members(2).await;
    let members = deployed.pool.repository::<sealing::Member>();
    let revised = sealing::Member {
        id: ids[0],
        email: Secret::new("revised@example.com".to_owned()),
    };
    let (wrote, mut written) = mpsc::channel(1);
    let (pool, row) = (deployed.pool.clone(), revised.clone());
    let writer = tokio::spawn(async move {
        let level = IsolationLevel::ReadCommitted;
        pool.transaction(level, async |tx| {
            tx.update(&row).await?;
            let _ = wrote.send(()).await;
            sleep(Duration::from_secs(2)).await;
            Ok::<_, DatabaseError>(())
        })
        .await
    });
    written.recv().await.expect("the other transaction wrote");

    let report = members.seal_stored(&ResealOptions::new()).await;
    let report = report.expect("sealed");

    writer.await.expect("joined").expect("committed");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (1, 1, 0), "{report:?}");
    let kept = members.find(&ids[0]).await.expect("read").expect("the row");
    assert_eq!(kept.email.expose(), "revised@example.com");
    assert_eq!(members.unsealed().await.expect("counted"), 0);
}

/// Members stored by code that knows the column as encrypted.
async fn sealed_members(deployed: &Deployed, count: usize) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for at in 0..count {
        let member = sealed::Member {
            id: Uuid::new_v4(),
            email: Secret::new(format!("member-{at}@example.com")),
        };
        let members = deployed.pool.repository::<sealed::Member>();
        members.insert(&member).await.expect("stored");
        ids.push(member.id);
    }
    ids
}

#[tokio::test]
async fn an_encrypted_column_is_unsealed_where_it_is_over_three_deploys() {
    let mut deployed = Deployed::at(&SEALED).await;
    let ids = sealed_members(&deployed, 3).await;

    // Deploy one: the field is `unsealing`. Its migration drops the marker; it reads what
    // is there and writes plain.
    let unmarking = generated(&SEALED, &UNSEALING);
    assert!(
        unmarking
            .ends_with("ALTER TABLE members DROP CONSTRAINT IF EXISTS fundamental_sealed_email;"),
        "{unmarking}"
    );
    deployed
        .apply("0002_email_unsealing", unmarking, &UNSEALING)
        .await;
    assert_eq!(deployed.drift(&UNSEALING).await, Vec::<String>::new());
    let members = deployed.pool.repository::<unsealing::Member>();
    let first = members.find(&ids[0]).await.expect("read").expect("the row");
    assert_eq!(first.email.expose(), "member-0@example.com");
    members.update(&first).await.expect("written");
    assert_eq!(deployed.stored(ids[0]).await, "member-0@example.com");

    // Deploy two: the stored envelopes are opened.
    assert_eq!(members.sealed().await.expect("counted"), 2);
    let report = members.unseal_stored(&ResealOptions::new()).await;
    let report = report.expect("unsealed");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (2, 0, 0), "{report:?}");
    assert_eq!(members.sealed().await.expect("counted"), 0);
    let again = members.unseal_stored(&ResealOptions::new()).await;
    assert_eq!(again.expect("unsealed").rewritten(), 0);

    // Deploy three: the field is plain, and its migration finds no envelope.
    let checking = generated(&UNSEALING, &UNSEALED);
    deployed
        .apply("0003_email_unsealed", checking, &UNSEALED)
        .await;
    assert_eq!(deployed.drift(&UNSEALED).await, Vec::<String>::new());
    let members = deployed.pool.repository::<unsealed::Member>();
    for (at, id) in ids.iter().enumerate() {
        let member = members.find(id).await.expect("read").expect("the row");
        assert_eq!(member.email, format!("member-{at}@example.com"));
    }
    assert_eq!(generated(&UNSEALED, &UNSEALED), "", "the declaration stays");
}

#[tokio::test]
async fn an_unsealing_ends_only_when_no_envelope_remains() {
    let mut deployed = Deployed::at(&SEALED).await;
    sealed_members(&deployed, 2).await;
    let unmarking = generated(&SEALED, &UNSEALING);
    deployed
        .apply("0002_email_unsealing", unmarking, &UNSEALING)
        .await;

    let checking = generated(&UNSEALING, &UNSEALED);
    let refused = deployed.try_apply("0003_email_unsealed", checking, &UNSEALED);
    let refused = refused.await.expect_err("refused");

    assert!(
        refused.contains(
            "MIGRATE_027: members.email still holds envelopes. Open them with unseal_stored"
        ),
        "{refused}"
    );
}
