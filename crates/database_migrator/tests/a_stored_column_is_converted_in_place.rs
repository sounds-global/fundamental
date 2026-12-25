//! A stored YSQL text column is sealed where it is, and unsealed where it is, over three
//! deploys: a field in transition that reads either form, whose migration records the
//! transition, a helper that converts the stored values, and the migration removing the
//! flag generates, which refuses while one is left; requires Docker.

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

/// The first deploy of a sealing: reads either form, writes envelopes.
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

/// An encrypted column like any other: where a sealing ends and an unsealing starts.
mod sealed {
    use super::{Model, SecretString, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The first deploy of an unsealing: a `String` that reads either form and writes plain.
mod unsealing {
    use super::{Model, Uuid};

    #[derive(Clone, Debug, Model)]
    #[model(sql, table = "members")]
    pub struct Member {
        #[model(id, shard = hash)]
        pub id: Uuid,
        #[model(unsealing)]
        pub email: String,
    }
}

static PLAIN: [fn() -> TableSchema; 1] = [<plain::Member as ModelSchema<SqlDb>>::table_schema];
static SEALING: [fn() -> TableSchema; 1] = [<sealing::Member as ModelSchema<SqlDb>>::table_schema];
static SEALED: [fn() -> TableSchema; 1] = [<sealed::Member as ModelSchema<SqlDb>>::table_schema];
static UNSEALING: [fn() -> TableSchema; 1] =
    [<unsealing::Member as ModelSchema<SqlDb>>::table_schema];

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
        let resolution = Resolution::new("the stored values are converted").expect("a reason");
        let runner = self.runner(tables);
        let settled = runner.resolve_sql(&self.pool, name, Resolve::Retry, &resolution);
        settled.await.expect("retried");
    }

    /// Seals what is stored, again while the engine still answers for the schema a refused
    /// statement left behind.
    async fn seal_stored(&self) -> u64 {
        let members = self.pool.repository::<sealing::Member>();
        for _ in 0..20 {
            match members.seal_stored(&ResealOptions::new()).await {
                Ok(report) => return report.rewritten(),
                Err(error) if format!("{error:?}").contains("schema version mismatch") => {
                    sleep(Duration::from_millis(250)).await;
                }
                Err(error) => panic!("sealed: {error:?}"),
            }
        }
        panic!("the engine kept answering for the old schema");
    }

    /// A plain value written past the models, as it is.
    async fn plant(&self, email: &str) -> Uuid {
        let id = Uuid::new_v4();
        let write = format!("INSERT INTO members (id, email) VALUES ('{id}', '{email}')");
        self.schema.pool().execute(&write).await.expect("planted");
        id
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

/// The sealing just entered is in the schema and no drift, and the plain member `id` is
/// read, and counted among five, with no key manager.
async fn recorded_and_read_with_no_key_manager(deployed: &Deployed, id: Uuid) {
    assert_eq!(deployed.drift(&SEALING).await, Vec::<String>::new());
    let drift = deployed.drift(&PLAIN).await;
    assert!(
        drift
            .iter()
            .any(|said| said.contains("recorded as converted in place")),
        "a transition the models no longer declare is drift: {drift:?}"
    );
    let keyless = deployed.schema.pool().repository::<sealing::Member>();
    let read = keyless.find(&id).await.expect("read").expect("the row");
    assert_eq!(read.email.expose(), "member-1@example.com");
    assert_eq!(keyless.stored_plain().await.expect("counted"), 5);
    let refused = keyless.seal_stored(&ResealOptions::new()).await;
    let refused = format!("{:?}", refused.expect_err("no keys"));
    assert!(refused.contains("ResealRefused"), "{refused}");
}

#[tokio::test]
async fn a_plain_column_is_sealed_where_it_is_over_three_deploys() {
    let mut deployed = Deployed::at(&PLAIN).await;
    let ids = deployed.plain_members(5).await;

    // Deploy one: the field is `sealing`. Its migration records the transition with a check
    // every value passes; the field reads what is there and seals what it writes.
    let entering = generated(&PLAIN, &SEALING);
    assert!(
        entering.ends_with(
            "ALTER TABLE members ADD CONSTRAINT fundamental_sealing_email CHECK (email ~ \
             '^|fundamental-sealing');"
        ),
        "{entering}"
    );
    deployed
        .apply("0002_email_sealing", entering, &SEALING)
        .await;
    recorded_and_read_with_no_key_manager(&deployed, ids[1]).await;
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

    // An envelope does not open without its key: it is refused, never read as text.
    let keyless = deployed.schema.pool().repository::<sealing::Member>();
    let refused = keyless.find(&newcomer.id).await;
    assert!(refused.is_err(), "{refused:?}");

    // Deploy two: the stored values are sealed, three rows a batch.
    assert_eq!(members.stored_plain().await.expect("counted"), 4);
    let options = ResealOptions::new().with_batch_size(3);
    let report = members.seal_stored(&options).await.expect("sealed");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (4, 0, 0), "{report:?}");
    assert!(report.complete() && report.batches() == 2, "{report:?}");
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
    let again = members.seal_stored(&options).await.expect("sealed");
    assert_eq!((again.rewritten(), again.batches()), (0, 0), "{again:?}");

    // Deploy three: `sealing` is gone. The column gains its marker, loses the check of its
    // transition, and is encrypted like any other.
    let marking = generated(&SEALING, &SEALED);
    deployed.apply("0003_email_sealed", marking, &SEALED).await;
    assert_eq!(deployed.drift(&SEALED).await, Vec::<String>::new());
    let members = deployed.pool.repository::<sealed::Member>();
    for (at, id) in ids.iter().enumerate() {
        let member = members.find(id).await.expect("read").expect("the row");
        assert_eq!(member.email.expose(), &format!("member-{at}@example.com"));
    }
    let plain = "UPDATE members SET email = 'plain@example.com'";
    let refused = deployed.pool.execute(plain).await.expect_err("refused");
    assert!(format!("{refused:?}").contains("fundamental_sealed_email"));
}

#[tokio::test]
async fn the_marker_step_says_what_to_run_while_a_plain_value_remains() {
    let mut deployed = Deployed::at(&PLAIN).await;
    deployed.plain_members(2).await;
    let entering = generated(&PLAIN, &SEALING);
    deployed
        .apply("0002_email_sealing", entering, &SEALING)
        .await;
    let members = deployed.pool.repository::<sealing::Member>();
    let sealed = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(sealed.expect("sealed").rewritten(), 2);
    // Code from before the first deploy is still running, and writes a plain value.
    deployed.plain_members(1).await;
    assert_eq!(members.stored_plain().await.expect("counted"), 1);

    let marking = generated(&SEALING, &SEALED);
    let refused = deployed.try_apply("0003_email_sealed", marking.clone(), &SEALED);
    let refused = refused.await.expect_err("refused");

    assert!(
        refused.contains("MIGRATE_026: 1 value(s) stored in members.email are still plain text"),
        "{refused}"
    );
    assert!(refused.contains("seal_stored"), "{refused}");
    // Edited to lose that statement, the migration still fails: the marker refuses the value.
    let by_hand = marking.split("\n\n").nth(1).expect("the marker");
    assert!(by_hand.starts_with("ALTER TABLE members ADD CONSTRAINT fundamental_sealed_email"));
    let refused = deployed.pool.execute_ddl(by_hand).await;
    let refused = format!("{:?}", refused.expect_err("refused"));
    assert!(refused.contains("fundamental_sealed_email"), "{refused}");
    // The column is still in transition: what is left is sealed, and the migration applies.
    assert_eq!(deployed.seal_stored().await, 1);
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
    deployed.retry("members/0003_email_sealed", &SEALED).await;
    deployed
        .again(&SEALED)
        .await
        .expect("nothing is left to apply");
    assert_eq!(deployed.drift(&SEALED).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_plain_value_that_starts_as_an_envelope_is_refused_and_left() {
    let mut deployed = Deployed::at(&PLAIN).await;
    let entering = generated(&PLAIN, &SEALING);
    deployed
        .apply("0002_email_sealing", entering, &SEALING)
        .await;
    let odd = deployed
        .plant(r#"{"ciphertext":"QUJD","key_id":"pii","note":"typed by a member"}"#)
        .await;
    let members = deployed.pool.repository::<sealing::Member>();

    let read = members.find(&odd).await;
    let report = members.seal_stored(&ResealOptions::new()).await;

    assert!(read.is_err(), "it is not read as text: {read:?}");
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
    assert_eq!(report.expect("ran").rewritten(), 0);
    assert!(deployed.stored(odd).await.contains("typed by a member"));
}

#[tokio::test]
async fn a_run_that_stops_goes_on_where_it_stopped() {
    let deployed = Deployed::at(&PLAIN).await;
    deployed.plain_members(5).await;
    let members = deployed.pool.repository::<sealing::Member>();

    let one_batch = ResealOptions::new().with_batch_size(2).with_max_batches(1);
    let stopped = members.seal_stored(&one_batch).await.expect("sealed");

    assert_eq!((stopped.rewritten(), stopped.complete()), (2, false));
    assert_eq!(members.stored_plain().await.expect("counted"), 3);
    let rest = members.seal_stored(&ResealOptions::new()).await;
    let rest = rest.expect("sealed");
    assert_eq!((rest.rewritten(), rest.complete()), (3, true), "{rest:?}");
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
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
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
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

/// What is plain already is read, and what is left is counted, with no key manager; an
/// envelope needs its key.
async fn unsealing_with_no_key_manager(deployed: &Deployed, plain: Uuid, sealed: Uuid) {
    let keyless = deployed.schema.pool().repository::<unsealing::Member>();
    let read = keyless.find(&plain).await.expect("read").expect("the row");
    assert_eq!(read.email, "member-0@example.com");
    assert_eq!(keyless.stored_sealed().await.expect("counted"), 2);
    let refused = keyless.find(&sealed).await;
    assert!(refused.is_err(), "an envelope needs its key: {refused:?}");
}

#[tokio::test]
async fn an_encrypted_column_is_unsealed_where_it_is_over_three_deploys() {
    let mut deployed = Deployed::at(&SEALED).await;
    let ids = sealed_members(&deployed, 3).await;

    // Deploy one: the field is a `String`, `unsealing`. Its migration swaps the marker for
    // the check of the transition; the field reads what is there and writes plain.
    let unmarking = generated(&SEALED, &UNSEALING);
    assert!(
        unmarking.contains("ADD CONSTRAINT fundamental_unsealing_email"),
        "{unmarking}"
    );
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
    assert_eq!(first.email, "member-0@example.com");
    members.update(&first).await.expect("written");
    assert_eq!(deployed.stored(ids[0]).await, "member-0@example.com");
    unsealing_with_no_key_manager(&deployed, ids[0], ids[1]).await;

    // Deploy two: the stored envelopes are opened. One that does not open is counted and
    // left.
    let odd = deployed
        .plant(r#"{"ciphertext":"QUJD","key_id":"gone","key_version":1}"#)
        .await;
    assert_eq!(members.stored_sealed().await.expect("counted"), 3);
    let report = members.open_stored(&ResealOptions::new()).await;
    let report = report.expect("opened");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (2, 0, 1), "{report:?}");
    assert_eq!(members.stored_sealed().await.expect("counted"), 1);

    // Deploy three: `unsealing` is gone. The migration counts the envelope that is left and
    // refuses; once it is gone, the migration applies and the field is plain.
    let checking = generated(&UNSEALING, &PLAIN);
    let refused = deployed.try_apply("0003_email_plain", checking, &PLAIN);
    let refused = refused.await.expect_err("refused");
    assert!(
        refused.contains("MIGRATE_027: 1 value(s) stored in members.email are still ciphertext"),
        "{refused}"
    );
    assert!(refused.contains("open_stored"), "{refused}");
    let remove = format!("DELETE FROM members WHERE id = '{odd}'");
    deployed
        .schema
        .pool()
        .execute(&remove)
        .await
        .expect("removed");
    let again = members.open_stored(&ResealOptions::new()).await;
    assert_eq!(again.expect("opened").rewritten(), 0);
    deployed.retry("members/0003_email_plain", &PLAIN).await;
    assert_eq!(deployed.drift(&PLAIN).await, Vec::<String>::new());
    let members = deployed.pool.repository::<plain::Member>();
    for (at, id) in ids.iter().enumerate() {
        let member = members.find(id).await.expect("read").expect("the row");
        assert_eq!(member.email, format!("member-{at}@example.com"));
    }
}

#[tokio::test]
async fn a_sealing_turns_back_to_plain_only_when_no_envelope_remains() {
    let mut deployed = Deployed::at(&PLAIN).await;
    deployed.plain_members(2).await;
    let entering = generated(&PLAIN, &SEALING);
    deployed
        .apply("0002_email_sealing", entering, &SEALING)
        .await;
    let members = deployed.pool.repository::<sealing::Member>();
    let sealed = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(sealed.expect("sealed").rewritten(), 2);

    // Straight back to plain is refused while the envelopes stand.
    let back = generated(&SEALING, &PLAIN);
    let counting = back
        .split("\n\n")
        .next()
        .expect("the statement that counts");
    let refused = deployed.pool.execute(counting).await;
    let refused = format!("{:?}", refused.expect_err("refused"));
    assert!(
        refused.contains("MIGRATE_027: 2 value(s) stored in members.email"),
        "{refused}"
    );

    // Through `unsealing` they are opened first.
    let turning = generated(&SEALING, &UNSEALING);
    deployed
        .apply("0003_email_unsealing", turning, &UNSEALING)
        .await;
    let members = deployed.pool.repository::<unsealing::Member>();
    let opened = members.open_stored(&ResealOptions::new()).await;
    assert_eq!(opened.expect("opened").rewritten(), 2);
    let ending = generated(&UNSEALING, &PLAIN);
    deployed.apply("0004_email_plain", ending, &PLAIN).await;
    assert_eq!(deployed.drift(&PLAIN).await, Vec::<String>::new());
}
