//! What a YSQL table's ciphertexts are sealed to changes over three deploys: a model that is
//! rebinding opens either binding and seals to the new one, a helper seals the stored values
//! again, and the migration that ends it refuses while one is left. A change with no
//! rebinding is refused before anything is written; requires Docker.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;
use std::time::Duration;

use fundamental_core::model::SqlDb;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::migration::generate::{Snapshot, next_statements};
use fundamental_db::migration::{
    EmbeddedMigration, EmbeddedMigrations, Lints, MigrationConfig, MigrationGuard, ModelSchema,
    Resolution, Resolve, TableSchema,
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

/// The member as first stored: the address is sealed to the id and the region.
mod bound {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The first deploy of a rebinding: the region is leaving what the address is sealed to.
mod leaving {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(unbound, rebinding)]
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The rebinding ended: the address is sealed to the id alone.
mod left {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(unbound)]
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The region retired.
mod gone {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members", retired(columns = ["region"]))]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

static BOUND: [fn() -> TableSchema; 1] = [<bound::Member as ModelSchema<SqlDb>>::table_schema];
static LEAVING: [fn() -> TableSchema; 1] = [<leaving::Member as ModelSchema<SqlDb>>::table_schema];
static LEFT: [fn() -> TableSchema; 1] = [<left::Member as ModelSchema<SqlDb>>::table_schema];
static GONE: [fn() -> TableSchema; 1] = [<gone::Member as ModelSchema<SqlDb>>::table_schema];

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

/// Why the generator writes nothing when the models go from `before` to `models`.
fn refused(before: Tables, models: Tables) -> String {
    let statements = next_statements(&snapshot(before), &snapshot(models), &Lints::default());
    let refused = statements.expect_err("refused");
    assert!(refused.iter().all(|change| change.rebound), "{refused:?}");
    refused[0].reason.clone()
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
        self.again(tables).await
    }

    /// Applies what is not applied yet of the migrations already named.
    async fn again(&self, tables: Tables) -> Result<(), String> {
        let applied = self.runner(tables).apply_sql(&self.pool).await;
        applied.map(|_| ()).map_err(|error| format!("{error:?}"))
    }

    /// Runs the failed migration `name` again from the step that failed, as
    /// `migrate resolve --retry` does.
    async fn retry(&self, name: &str, tables: Tables) {
        let resolution = Resolution::new("the stored rows are rebound").expect("a reason");
        let runner = self.runner(tables);
        let settled = runner.resolve_sql(&self.pool, name, Resolve::Retry, &resolution);
        settled.await.expect("retried");
    }

    /// Rebinds what is stored, again while the engine still answers for the schema a
    /// refused statement left behind.
    async fn rebind(&self) -> u64 {
        let members = self.pool.repository::<leaving::Member>();
        for _ in 0..20 {
            match members.rebind(&ResealOptions::new()).await {
                Ok(report) => return report.rewritten(),
                Err(error) if format!("{error:?}").contains("schema version mismatch") => {
                    sleep(Duration::from_millis(250)).await;
                }
                Err(error) => panic!("rebound: {error:?}"),
            }
        }
        panic!("the engine kept answering for the old schema");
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

    /// `count` members stored by code from before the rebinding: sealed to id and region.
    async fn members(&self, count: usize) -> Vec<Uuid> {
        let mut ids = Vec::new();
        for at in 0..count {
            let member = bound::Member {
                id: Uuid::new_v4(),
                region: "eu".to_owned(),
                email: Secret::new(format!("member-{at}@example.com")),
            };
            let members = self.pool.repository::<bound::Member>();
            members.insert(&member).await.expect("stored");
            ids.push(member.id);
        }
        ids
    }

    /// How many rows are still sealed to the columns before, counted with no key manager.
    async fn pending(&self) -> u64 {
        let keyless = self.schema.pool().repository::<leaving::Member>();
        keyless.rebind_pending().await.expect("counted")
    }
}

fn is_marked(stored: &str) -> bool {
    let id = <leaving::Member as fundamental_core::Model>::rebinding().expect("rebinding");
    stored.ends_with(&format!(",\"binding\":\"{id}\"}}"))
}

#[test]
fn a_change_of_what_ciphertexts_are_sealed_to_is_refused_with_the_route() {
    for (models, said) in [
        (&GONE as Tables, "no longer bound: `region`"),
        (&LEFT, "no longer bound: `region`"),
    ] {
        let reason = refused(&BOUND, models);
        assert!(reason.contains(said), "{reason}");
        assert!(
            reason.contains("`#[model(unbound, rebinding)]`"),
            "{reason}"
        );
    }
    let reason = refused(&LEFT, &BOUND);
    assert!(reason.contains("newly bound: `region`"), "{reason}");
    // The column may go in the step that ends its rebinding, behind the statement that
    // refuses while a row is still sealed to it.
    let both = generated(&LEAVING, &GONE);
    let guard = both.find("MIGRATE_029").expect("the refusing statement");
    let dropped = both.find("DROP COLUMN IF EXISTS region").expect("the drop");
    assert!(guard < dropped, "{both}");
}

/// Deploy one of the rebinding is recorded in the schema, and is no drift.
async fn recorded(deployed: &mut Deployed) {
    let entering = generated(&BOUND, &LEAVING);
    assert!(
        entering.contains("ADD CONSTRAINT fundamental_rebinding_"),
        "{entering}"
    );
    deployed
        .apply("0002_region_leaving", entering, &LEAVING)
        .await;
    assert_eq!(deployed.drift(&LEAVING).await, Vec::<String>::new());
}

/// What the first deploy of the rebinding reads and writes. Answers the id of a member it
/// stored.
async fn entered(deployed: &Deployed, ids: &[Uuid]) -> Uuid {
    let members = deployed.pool.repository::<leaving::Member>();
    let first = members.find(&ids[0]).await.expect("read").expect("the row");
    assert_eq!(first.email.expose(), "member-0@example.com");
    assert!(!is_marked(&deployed.stored(ids[0]).await));
    members.update(&first).await.expect("written");
    assert!(is_marked(&deployed.stored(ids[0]).await));
    let newcomer = leaving::Member {
        id: Uuid::new_v4(),
        region: "us".to_owned(),
        email: Secret::new("newcomer@example.com".to_owned()),
    };
    members.insert(&newcomer).await.expect("stored");
    let read = members.find(&ids[0]).await.expect("read");
    assert_eq!(
        read.expect("the row").email.expose(),
        "member-0@example.com"
    );
    let read = members.find(&newcomer.id).await.expect("read");
    assert_eq!(
        read.expect("the row").email.expose(),
        "newcomer@example.com"
    );
    // Code from before this deploy cannot open what this one wrote.
    let before = deployed.pool.repository::<bound::Member>();
    assert!(before.find(&newcomer.id).await.is_err());
    newcomer.id
}

#[tokio::test]
async fn a_bound_column_leaves_the_binding_over_three_deploys_and_is_then_retired() {
    let mut deployed = Deployed::at(&BOUND).await;
    let ids = deployed.members(5).await;
    recorded(&mut deployed).await;
    let newcomer = entered(&deployed, &ids).await;

    // Deploy two: the stored rows are rebound, three a batch.
    assert_eq!(deployed.pending().await, 4);
    let members = deployed.pool.repository::<leaving::Member>();
    let options = ResealOptions::new().with_batch_size(3);
    let report = members.rebind(&options).await.expect("rebound");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (4, 0, 0), "{report:?}");
    assert!(report.complete() && report.batches() == 2, "{report:?}");
    assert_eq!(deployed.pending().await, 0);
    let again = members.rebind(&options).await.expect("rebound");
    assert_eq!((again.rewritten(), again.batches()), (0, 0), "{again:?}");

    // Deploy three: `rebinding` is gone, and the check that recorded it.
    let ending = generated(&LEAVING, &LEFT);
    assert!(ending.contains("MIGRATE_029"), "{ending}");
    deployed.apply("0003_region_left", ending, &LEFT).await;
    assert_eq!(deployed.drift(&LEFT).await, Vec::<String>::new());

    // The column that left the binding is retired, and every value still opens.
    let retiring = generated(&LEFT, &GONE);
    assert_eq!(
        retiring,
        "ALTER TABLE members DROP COLUMN IF EXISTS region;"
    );
    deployed.apply("0004_region_retired", retiring, &GONE).await;
    assert_eq!(deployed.drift(&GONE).await, Vec::<String>::new());
    let members = deployed.pool.repository::<gone::Member>();
    for (at, id) in ids.iter().enumerate() {
        let member = members.find(id).await.expect("read").expect("the row");
        assert_eq!(member.email.expose(), &format!("member-{at}@example.com"));
    }
    let read = members
        .find(&newcomer)
        .await
        .expect("read")
        .expect("the row");
    assert_eq!(read.email.expose(), "newcomer@example.com");
    // What it writes from here carries no mark, and reads as any envelope.
    members.update(&read).await.expect("written");
    assert!(!deployed.stored(newcomer).await.contains("\"binding\""));
    let read = members
        .find(&newcomer)
        .await
        .expect("read")
        .expect("the row");
    assert_eq!(read.email.expose(), "newcomer@example.com");
}

#[tokio::test]
async fn the_step_that_ends_a_rebinding_refuses_while_old_code_still_writes() {
    let mut deployed = Deployed::at(&BOUND).await;
    let ids = deployed.members(2).await;
    let entering = generated(&BOUND, &LEAVING);
    deployed
        .apply("0002_region_leaving", entering, &LEAVING)
        .await;
    assert_eq!(deployed.rebind().await, 2);
    // Code from before the first deploy is still running, and seals to the columns before.
    let late = deployed.members(1).await;
    assert_eq!(deployed.pending().await, 1);

    let ending = generated(&LEAVING, &LEFT);
    let refused = deployed.try_apply("0003_region_left", ending, &LEFT);
    let refused = refused.await.expect_err("refused");

    assert!(
        refused.contains("MIGRATE_029: 1 row(s) of members hold a value still sealed"),
        "{refused}"
    );
    assert!(refused.contains("rebind_pending"), "{refused}");
    // The model is still rebinding: what is left is rebound, and the migration applies.
    assert_eq!(deployed.rebind().await, 1);
    assert_eq!(deployed.pending().await, 0);
    deployed.retry("members/0003_region_left", &LEFT).await;
    deployed
        .again(&LEFT)
        .await
        .expect("nothing is left to apply");
    assert_eq!(deployed.drift(&LEFT).await, Vec::<String>::new());
    let members = deployed.pool.repository::<left::Member>();
    for id in ids.iter().chain(&late) {
        let member = members.find(id).await.expect("read").expect("the row");
        assert!(member.email.expose().ends_with("@example.com"));
    }
}

#[tokio::test]
async fn a_rebinding_that_stops_goes_on_where_it_stopped() {
    let deployed = Deployed::at(&BOUND).await;
    deployed.members(5).await;
    let members = deployed.pool.repository::<leaving::Member>();

    let one_batch = ResealOptions::new().with_batch_size(2).with_max_batches(1);
    let stopped = members.rebind(&one_batch).await.expect("rebound");

    assert_eq!((stopped.rewritten(), stopped.complete()), (2, false));
    assert_eq!(deployed.pending().await, 3);
    let rest = members.rebind(&ResealOptions::new()).await;
    let rest = rest.expect("rebound");
    assert_eq!((rest.rewritten(), rest.complete()), (3, true), "{rest:?}");
    assert_eq!(deployed.pending().await, 0);
}

#[tokio::test]
async fn a_row_another_transaction_changes_first_is_left_to_that_write() {
    let deployed = Deployed::at(&BOUND).await;
    let ids = deployed.members(2).await;
    let members = deployed.pool.repository::<leaving::Member>();
    let revised = leaving::Member {
        id: ids[0],
        region: "eu".to_owned(),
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

    let report = members.rebind(&ResealOptions::new()).await;
    let report = report.expect("rebound");

    writer.await.expect("joined").expect("committed");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (1, 1, 0), "{report:?}");
    let kept = members.find(&ids[0]).await.expect("read").expect("the row");
    assert_eq!(kept.email.expose(), "revised@example.com");
    assert_eq!(deployed.pending().await, 0);
}

#[tokio::test]
async fn a_value_that_opens_under_neither_binding_is_counted_and_left() {
    let deployed = Deployed::at(&BOUND).await;
    let ids = deployed.members(2).await;
    // A bound column written past the model: the row's ciphertext no longer opens.
    let moved = format!("UPDATE members SET region = 'us' WHERE id = '{}'", ids[1]);
    deployed
        .schema
        .pool()
        .execute(&moved)
        .await
        .expect("written");
    let members = deployed.pool.repository::<leaving::Member>();
    let before = deployed.stored(ids[1]).await;

    let report = members
        .rebind(&ResealOptions::new())
        .await
        .expect("rebound");

    let done = (report.rewritten(), report.failed(), report.complete());
    assert_eq!(done, (1, 1, true), "{report:?}");
    assert_eq!(deployed.stored(ids[1]).await, before);
    assert_eq!(deployed.pending().await, 1);
    assert!(members.find(&ids[1]).await.is_err());
}
