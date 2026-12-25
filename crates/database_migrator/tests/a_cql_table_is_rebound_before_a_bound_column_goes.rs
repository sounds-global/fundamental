//! What a YCQL table's ciphertexts are sealed to changes over three deploys: a model that is
//! rebinding opens either binding and seals to the new one, a helper seals the stored values
//! again, and the migrate run that ends it counts what is left and refuses while there is
//! one. A change with no rebinding is refused before anything is applied; requires Docker.

#![cfg(not(target_arch = "wasm32"))]
// The runner's nested futures exceed rustc's default layout depth.
#![recursion_limit = "256"]

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::CqlDb;
use fundamental_core::model::sql::{Level, Lint};
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_cql::{CqlPool, CqlRepository};
use fundamental_db::migration::{
    Lints, MigrationConfig, MigrationError, MigrationGuard, ModelSchema,
};
use fundamental_db::{KeyedRepository, Repository, ResealOptions};
use fundamental_db_migrator::{MigrateRunner, MigrationCheck};
use fundamental_encryption::KeyManager;
use fundamental_macros::Model;
use fundamental_test_containers::cql::{CqlKeyspace, CqlNode};
use tempfile::TempDir;

/// The member as first stored: the address is sealed to the key and the region.
mod bound {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The first deploy of a rebinding: the region is leaving what the address is sealed to.
mod leaving {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        #[model(unbound, rebinding)]
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The rebinding ended: the address is sealed to the key alone.
mod left {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        #[model(unbound)]
        pub region: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The region retired.
mod gone {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        #[model(encrypted = "pii")]
        pub email: SecretString,
    }
}

/// The key of the member `id`.
fn key(id: &str) -> (String, String) {
    ("acme".to_owned(), id.to_owned())
}

fn address(id: &str) -> String {
    format!("{id}@example.com")
}

/// A keyspace whose first migration made the members, deployed model by model.
struct Deployed {
    keyspace: CqlKeyspace,
    pool: CqlPool,
    dir: TempDir,
}

impl Deployed {
    /// A keyspace at the bound model, holding the members `ids`.
    async fn bound(ids: &[&str]) -> Self {
        let node = CqlNode::shared().await.expect("a YCQL node");
        let keyspace = CqlKeyspace::mint(node).await.expect("a test keyspace");
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let keys = Arc::new(keys.build().expect("a key manager"));
        let pool = keyspace.pool().clone().with_key_manager(keys);
        let dir = TempDir::new().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("cql")).expect("migration dir");
        let deployed = Self {
            keyspace,
            pool,
            dir,
        };
        deployed.file(
            "0001_members",
            "CREATE TABLE members (tenant text, id text, region text, email text, \
             PRIMARY KEY ((tenant), id));",
        );
        deployed.migrate::<bound::Member>().await.expect("created");
        deployed.members(ids).await;
        deployed
    }

    /// A keyspace whose first deploy of the rebinding ran its migrate.
    async fn leaving(ids: &[&str]) -> Self {
        let deployed = Self::bound(ids).await;
        deployed
            .migrate::<leaving::Member>()
            .await
            .expect("entered");
        deployed
    }

    /// Writes the migration `name`.
    fn file(&self, name: &str, up: &str) {
        let path = self.dir.path().join(format!("cql/{name}.up.cql"));
        std::fs::write(path, up).expect("a migration file");
    }

    /// Stores the members `ids` as code from before the rebinding does.
    async fn members(&self, ids: &[&str]) {
        let members: CqlRepository<bound::Member> = self.pool.repository();
        for id in ids {
            let member = bound::Member {
                tenant: "acme".to_owned(),
                id: (*id).to_owned(),
                region: "eu".to_owned(),
                email: Secret::new(address(id)),
            };
            members.insert(&member).await.expect("stored");
        }
    }

    fn runner<M: ModelSchema<CqlDb>>(&self) -> MigrateRunner {
        MigrateRunner::new(
            MigrationConfig {
                migrations_dir: self.dir.path().to_path_buf(),
                environment: "test".to_string(),
                is_protected: false,
            },
            // The one drop these deploys make is the retirement they end with.
            MigrationGuard::new(
                1_000,
                Lints::default().with(Lint::Destructive, Level::Allow),
                &[],
            ),
        )
        .cql_model::<M>()
    }

    /// The migrate run of a deploy whose model is `M`.
    async fn migrate<M: ModelSchema<CqlDb>>(&self) -> Result<(), MigrationError> {
        self.runner::<M>().apply_cql(&self.pool).await.map(|_| ())
    }

    /// The migrate run of a deploy whose model is `M`, refused: its code and its text.
    async fn refused<M: ModelSchema<CqlDb>>(&self) -> (&'static str, String) {
        let refused = self.migrate::<M>().await.expect_err("refused");
        (refused.error_code(), refused.to_string())
    }

    /// What `migrate check` finds for a deploy whose model is `M`.
    async fn check<M: ModelSchema<CqlDb>>(&self) -> Result<MigrationCheck, MigrationError> {
        self.runner::<M>().check_cql(&self.pool).await
    }

    /// What the table holds as the address of the member `id`.
    async fn stored(&self, id: &str) -> String {
        let read = "SELECT email FROM members WHERE tenant = 'acme' AND id = ?";
        let session = self.keyspace.session();
        let rows = session.inner().query_unpaged(read, (id,)).await;
        let rows = rows.expect("read").into_rows_result().expect("rows");
        let mut rows = rows.rows::<(String,)>().expect("typed rows");
        rows.next().expect("one row").expect("a stored value").0
    }

    /// The rows still sealed to the columns before.
    async fn pending(&self) -> u64 {
        let members: CqlRepository<leaving::Member> = self.pool.repository();
        members.rebind_pending().await.expect("counted")
    }
}

fn is_marked(stored: &str) -> bool {
    let id = <leaving::Member as fundamental_core::Model>::rebinding().expect("rebinding");
    stored.ends_with(&format!(",\"binding\":\"{id}\"}}"))
}

#[tokio::test]
async fn a_change_of_what_ciphertexts_are_sealed_to_is_refused_with_the_route() {
    let deployed = Deployed::bound(&["a"]).await;

    for (code, text) in [
        deployed.refused::<left::Member>().await,
        deployed.refused::<gone::Member>().await,
    ] {
        assert_eq!(code, "MIGRATE_033", "{text}");
        assert!(text.contains("no longer bound: `region`"), "{text}");
        assert!(text.contains("`#[model(unbound, rebinding)]`"), "{text}");
    }
    let checked = deployed.check::<left::Member>().await;
    let checked = checked.expect_err("the check refuses it too");
    assert_eq!(checked.error_code(), "MIGRATE_033");
    // Nothing was recorded: the model that was deployed still migrates, and reads.
    deployed
        .migrate::<bound::Member>()
        .await
        .expect("as recorded");
    let members: CqlRepository<bound::Member> = deployed.pool.repository();
    let found = members.find(&key("a")).await.expect("read");
    assert_eq!(found.expect("the member").email.expose(), &address("a"));

    // The reverse, a column entering the binding, is refused the same way.
    let deployed = Deployed::bound(&[]).await;
    deployed
        .migrate::<leaving::Member>()
        .await
        .expect("entered");
    deployed.migrate::<left::Member>().await.expect("ended");
    let (code, text) = deployed.refused::<bound::Member>().await;
    assert_eq!(code, "MIGRATE_033", "{text}");
    assert!(text.contains("newly bound: `region`"), "{text}");
}

/// What the first deploy of the rebinding reads and writes.
async fn entered(deployed: &Deployed) {
    let members: CqlRepository<leaving::Member> = deployed.pool.repository();
    let first = members.find(&key("m0")).await.expect("read");
    let first = first.expect("the row");
    assert_eq!(first.email.expose(), &address("m0"));
    assert!(!is_marked(&deployed.stored("m0").await));
    members.update(&first).await.expect("written");
    assert!(is_marked(&deployed.stored("m0").await));
    let newcomer = leaving::Member {
        tenant: "acme".to_owned(),
        id: "newcomer".to_owned(),
        region: "us".to_owned(),
        email: Secret::new(address("newcomer")),
    };
    members.insert(&newcomer).await.expect("stored");
    for id in ["m0", "m1", "newcomer"] {
        let read = members.find(&key(id)).await.expect("read");
        assert_eq!(read.expect("the row").email.expose(), &address(id));
    }
    // Code from before this deploy cannot open what this one wrote.
    let before: CqlRepository<bound::Member> = deployed.pool.repository();
    assert!(before.find(&key("newcomer")).await.is_err());
}

#[tokio::test]
async fn a_bound_column_leaves_the_binding_over_three_deploys_and_is_then_retired() {
    let ids = ["m0", "m1", "m2", "m3", "m4"];
    let deployed = Deployed::leaving(&ids).await;
    entered(&deployed).await;

    // Deploy two: the stored rows are rebound, three a page.
    assert_eq!(deployed.pending().await, 4);
    let members: CqlRepository<leaving::Member> = deployed.pool.repository();
    let options = ResealOptions::new().with_batch_size(3);
    let report = members.rebind(&options).await.expect("rebound");
    let done = (report.rewritten(), report.skipped(), report.failed());
    assert_eq!(done, (4, 0, 0), "{report:?}");
    assert!(report.complete(), "{report:?}");
    assert_eq!(deployed.pending().await, 0);
    let again = members.rebind(&options).await.expect("rebound");
    assert_eq!(again.rewritten(), 0, "{again:?}");

    // Deploy three: `rebinding` is gone, and its migrate run ends the rebinding.
    deployed.migrate::<left::Member>().await.expect("ended");

    // The column that left the binding is retired, and every value still opens.
    deployed.file("0002_region_retired", "ALTER TABLE members DROP region;");
    deployed.migrate::<gone::Member>().await.expect("retired");
    let check = deployed.check::<gone::Member>().await.expect("checked");
    assert!(check.drift.is_empty(), "{:?}", check.drift);
    let members: CqlRepository<gone::Member> = deployed.pool.repository();
    for id in ids.iter().chain(&["newcomer"]) {
        let member = members.find(&key(id)).await.expect("read");
        assert_eq!(member.expect("the row").email.expose(), &address(id));
    }
    // What it writes from here carries no mark, and reads as any envelope.
    let read = members.find(&key("newcomer")).await.expect("read");
    let read = read.expect("the row");
    members.update(&read).await.expect("written");
    assert!(!deployed.stored("newcomer").await.contains("\"binding\""));
    let read = members.find(&key("newcomer")).await.expect("read");
    assert_eq!(read.expect("the row").email.expose(), &address("newcomer"));
}

#[tokio::test]
async fn the_step_that_ends_a_rebinding_refuses_while_old_code_still_writes() {
    let deployed = Deployed::leaving(&["a", "b"]).await;

    // Ended before anything was rebound.
    let (code, text) = deployed.refused::<left::Member>().await;
    assert_eq!(code, "MIGRATE_034", "{text}");
    assert!(
        text.starts_with("2 row(s) of members hold a value still sealed"),
        "{text}"
    );

    let members: CqlRepository<leaving::Member> = deployed.pool.repository();
    let report = members.rebind(&ResealOptions::new()).await;
    assert_eq!(report.expect("rebound").rewritten(), 2);
    // Code from before the first deploy is still running, and seals to the columns before.
    deployed.members(&["late"]).await;
    assert_eq!(deployed.pending().await, 1);

    // Retiring the column in the same step is held to the same count.
    let (code, text) = deployed.refused::<gone::Member>().await;
    assert_eq!(code, "MIGRATE_034", "{text}");
    let (code, text) = deployed.refused::<left::Member>().await;
    assert_eq!(code, "MIGRATE_034", "{text}");
    assert!(
        text.starts_with("1 row(s) of members hold a value still sealed"),
        "{text}"
    );
    assert!(text.contains("rebind_pending"), "{text}");

    // The model is still rebinding: what is left is rebound, and the step is taken.
    let report = members.rebind(&ResealOptions::new()).await;
    assert_eq!(report.expect("rebound").rewritten(), 1);
    deployed.migrate::<left::Member>().await.expect("ended");
    let members: CqlRepository<left::Member> = deployed.pool.repository();
    for id in ["a", "b", "late"] {
        let member = members.find(&key(id)).await.expect("read");
        assert_eq!(member.expect("the row").email.expose(), &address(id));
    }
}

#[tokio::test]
async fn a_rebinding_that_stops_goes_on_where_it_stopped() {
    let deployed = Deployed::leaving(&["a", "b", "c"]).await;
    let members: CqlRepository<leaving::Member> = deployed.pool.repository();

    let one_batch = ResealOptions::new().with_batch_size(1).with_max_batches(1);
    let stopped = members.rebind(&one_batch).await.expect("rebound");

    assert!(
        !stopped.complete() && stopped.rewritten() <= 1,
        "{stopped:?}"
    );
    let left = deployed.pending().await;
    assert_eq!(left, 3 - stopped.rewritten());
    let rest = members.rebind(&ResealOptions::new()).await;
    let rest = rest.expect("rebound");
    assert_eq!(
        (rest.rewritten(), rest.complete()),
        (left, true),
        "{rest:?}"
    );
    assert_eq!(deployed.pending().await, 0);
}

#[tokio::test]
async fn a_value_the_application_writes_beside_a_rebinding_is_never_lost() {
    let ids: Vec<String> = (0..40).map(|at| format!("m{at:02}")).collect();
    let listed: Vec<&str> = ids.iter().map(String::as_str).collect();
    let deployed = Deployed::leaving(&listed).await;
    let members: CqlRepository<leaving::Member> = deployed.pool.repository();
    let writes: CqlRepository<leaving::Member> = deployed.pool.repository();
    let revised = |id: &str| format!("revised-{id}@example.com");
    // Every member is rewritten by the application while the rebinding pages over the table.
    let rewritten = ids.clone();
    let writer = tokio::spawn(async move {
        for id in rewritten.iter().rev() {
            let member = leaving::Member {
                tenant: "acme".to_owned(),
                id: id.clone(),
                region: "eu".to_owned(),
                email: Secret::new(format!("revised-{id}@example.com")),
            };
            writes.update(&member).await.expect("updated");
        }
    });

    let options = ResealOptions::new().with_batch_size(5);
    let report = members.rebind(&options).await.expect("rebound");
    writer.await.expect("the writer finished");

    // Whichever came first for a value, it is the application's that is stored.
    assert_eq!(report.failed(), 0, "{report:?}");
    let settled = members.rebind(&options).await.expect("rebound");
    assert_eq!(
        (settled.rewritten(), settled.failed()),
        (0, 0),
        "{settled:?}"
    );
    assert_eq!(deployed.pending().await, 0);
    for id in &ids {
        let found = members.find(&key(id)).await.expect("read");
        assert_eq!(found.expect("the member").email.expose(), &revised(id));
    }
}

#[tokio::test]
async fn a_value_that_opens_under_neither_binding_is_counted_and_left() {
    let deployed = Deployed::leaving(&["a", "b"]).await;
    // A bound column written past the model: the row's ciphertext no longer opens.
    let moved = "UPDATE members SET region = 'us' WHERE tenant = 'acme' AND id = 'b'";
    let session = deployed.keyspace.session();
    let written = session.inner().query_unpaged(moved, &[]).await;
    written.expect("written");
    let members: CqlRepository<leaving::Member> = deployed.pool.repository();
    let before = deployed.stored("b").await;

    let report = members.rebind(&ResealOptions::new()).await;
    let report = report.expect("rebound");

    let done = (report.rewritten(), report.failed(), report.complete());
    assert_eq!(done, (1, 1, true), "{report:?}");
    assert_eq!(deployed.stored("b").await, before);
    assert_eq!(deployed.pending().await, 1);
    assert!(members.find(&key("b")).await.is_err());
}
