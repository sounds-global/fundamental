//! A stored YCQL text column is sealed where it is, and unsealed where it is, over three
//! deploys: a field in transition that reads either form, whose migrate run records the
//! transition, a helper that converts the stored values, and the migrate run that ends the
//! transition, which counts what is left and refuses while there is one; requires Docker.

#![cfg(not(target_arch = "wasm32"))]
// The runner's nested futures exceed rustc's default layout depth.
#![recursion_limit = "256"]

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::CqlDb;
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

/// The member as first stored: the address in plain text.
mod plain {
    use super::Model;

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        pub email: String,
    }
}

/// The first deploy of a sealing: reads either form, writes envelopes.
mod sealing {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        #[model(encrypted = "pii", sealing)]
        pub email: SecretString,
    }
}

/// An encrypted column like any other: where a sealing ends and an unsealing starts.
mod sealed {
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

/// The first deploy of an unsealing: a `String` that reads either form and writes plain.
mod unsealing {
    use super::Model;

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        #[model(unsealing)]
        pub email: String,
    }
}

/// The key of the member `id`.
fn key(id: &str) -> (String, String) {
    ("acme".to_owned(), id.to_owned())
}

/// The address the member `id` was first stored with.
fn address(id: &str) -> String {
    format!("{id}@example.com")
}

fn plain_member(id: &str) -> plain::Member {
    plain::Member {
        tenant: "acme".to_owned(),
        id: id.to_owned(),
        email: address(id),
    }
}

/// A keyspace whose one migration made the members, deployed model by model.
struct Deployed {
    keyspace: CqlKeyspace,
    pool: CqlPool,
    dir: TempDir,
}

impl Deployed {
    /// A keyspace at the plain model, holding the members `ids` in plain text.
    async fn plain(ids: &[&str]) -> Self {
        let node = CqlNode::shared().await.expect("a YCQL node");
        let keyspace = CqlKeyspace::mint(node).await.expect("a test keyspace");
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let keys = Arc::new(keys.build().expect("a key manager"));
        let pool = keyspace.pool().clone().with_key_manager(keys);
        let dir = TempDir::new().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("cql")).expect("migration dir");
        std::fs::write(
            dir.path().join("cql/0001_members.up.cql"),
            "CREATE TABLE members (tenant text, id text, email text, PRIMARY KEY ((tenant), id));",
        )
        .expect("the first migration");
        let deployed = Self {
            keyspace,
            pool,
            dir,
        };
        deployed.migrate::<plain::Member>().await.expect("created");
        let members: CqlRepository<plain::Member> = deployed.pool.repository();
        for id in ids {
            members.insert(&plain_member(id)).await.expect("stored");
        }
        deployed
    }

    /// A keyspace taken to the sealed model, every one of `ids` an envelope.
    async fn sealed(ids: &[&str]) -> Self {
        let deployed = Self::plain(ids).await;
        deployed
            .migrate::<sealing::Member>()
            .await
            .expect("entered");
        let sealing: CqlRepository<sealing::Member> = deployed.pool.repository();
        let report = sealing.seal_stored(&ResealOptions::new()).await;
        assert!(report.expect("sealed").is_clean());
        deployed.migrate::<sealed::Member>().await.expect("ended");
        deployed
    }

    fn runner<M: ModelSchema<CqlDb>>(&self) -> MigrateRunner {
        MigrateRunner::new(
            MigrationConfig {
                migrations_dir: self.dir.path().to_path_buf(),
                environment: "test".to_string(),
                is_protected: false,
            },
            MigrationGuard::new(1_000, Lints::default(), &[]),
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
}

fn is_envelope(stored: &str) -> bool {
    stored.starts_with('{') && stored.contains("\"ciphertext\"")
}

#[tokio::test]
async fn a_column_does_not_go_between_plain_and_encrypted_in_one_step() {
    let deployed = Deployed::plain(&["a"]).await;

    let (code, text) = deployed.refused::<sealed::Member>().await;
    assert_eq!(code, "MIGRATE_030", "{text}");
    assert!(text.contains("mark the field `sealing`"), "{text}");
    let checked = deployed.check::<sealed::Member>().await;
    let checked = checked.expect_err("the check refuses it too");
    assert_eq!(checked.error_code(), "MIGRATE_030");
    assert_eq!(
        deployed.stored("a").await,
        address("a"),
        "nothing was applied"
    );

    let deployed = Deployed::sealed(&["a"]).await;
    let (code, text) = deployed.refused::<plain::Member>().await;
    assert_eq!(code, "MIGRATE_030", "{text}");
    assert!(text.contains("`unsealing`"), "{text}");
    // The model that was recorded still migrates.
    deployed
        .migrate::<sealed::Member>()
        .await
        .expect("as recorded");
}

#[tokio::test]
async fn a_stored_column_is_sealed_in_place_over_three_deploys() {
    let deployed = Deployed::plain(&["a", "b", "c"]).await;

    // First deploy: the field is `sealing`. Its migrate run records the transition.
    deployed
        .migrate::<sealing::Member>()
        .await
        .expect("entered");
    let members: CqlRepository<sealing::Member> = deployed.pool.repository();
    let found = members
        .find(&key("a"))
        .await
        .expect("a plain value is read");
    assert_eq!(found.expect("the member").email.expose(), &address("a"));
    let written = sealing::Member {
        tenant: "acme".to_owned(),
        id: "d".to_owned(),
        email: Secret::new(address("d")),
    };
    members.insert(&written).await.expect("stored");
    assert!(is_envelope(&deployed.stored("d").await), "writes seal");
    assert_eq!(members.stored_plain().await.expect("counted"), 3);

    // Second step: what is stored is sealed.
    let options = ResealOptions::new().with_batch_size(2);
    let report = members.seal_stored(&options).await.expect("sealed");
    assert_eq!((report.rewritten(), report.failed()), (3, 0), "{report:?}");
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
    let again = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(
        again.expect("sealed").rewritten(),
        0,
        "nothing is sealed twice"
    );

    // Third deploy: `sealing` is removed, and the migrate run ends the transition.
    deployed.migrate::<sealed::Member>().await.expect("ended");
    let members: CqlRepository<sealed::Member> = deployed.pool.repository();
    for id in ["a", "b", "c", "d"] {
        assert!(is_envelope(&deployed.stored(id).await), "{id}");
        let found = members.find(&key(id)).await.expect("read");
        assert_eq!(found.expect("the member").email.expose(), &address(id));
    }
    let check = deployed.check::<sealed::Member>().await;
    assert!(!check.expect("checked").has_unapplied());
}

#[tokio::test]
async fn a_stored_column_is_unsealed_in_place_over_three_deploys() {
    let deployed = Deployed::sealed(&["a", "b"]).await;

    deployed
        .migrate::<unsealing::Member>()
        .await
        .expect("entered");
    let members: CqlRepository<unsealing::Member> = deployed.pool.repository();
    let found = members.find(&key("a")).await.expect("an envelope is read");
    assert_eq!(found.expect("the member").email, address("a"));
    assert_eq!(members.stored_sealed().await.expect("counted"), 2);

    // Ending the transition now would hand the envelopes out as the value.
    let (code, text) = deployed.refused::<plain::Member>().await;
    assert_eq!(code, "MIGRATE_032", "{text}");
    assert!(
        text.starts_with("2 value(s) stored in members.email"),
        "{text}"
    );

    let report = members.open_stored(&ResealOptions::new()).await;
    let report = report.expect("opened");
    assert_eq!((report.rewritten(), report.failed()), (2, 0), "{report:?}");
    assert_eq!(members.stored_sealed().await.expect("counted"), 0);

    deployed.migrate::<plain::Member>().await.expect("ended");
    let members: CqlRepository<plain::Member> = deployed.pool.repository();
    for id in ["a", "b"] {
        assert_eq!(deployed.stored(id).await, address(id));
        let found = members.find(&key(id)).await.expect("read");
        assert_eq!(found.expect("the member").email, address(id));
    }
}

#[tokio::test]
async fn the_step_that_ends_a_sealing_refuses_while_old_code_still_writes() {
    let deployed = Deployed::plain(&["a", "b"]).await;
    deployed
        .migrate::<sealing::Member>()
        .await
        .expect("entered");

    // Ended before anything was sealed.
    let (code, text) = deployed.refused::<sealed::Member>().await;
    assert_eq!(code, "MIGRATE_031", "{text}");
    assert!(
        text.starts_with("2 value(s) stored in members.email"),
        "{text}"
    );

    let members: CqlRepository<sealing::Member> = deployed.pool.repository();
    let report = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(report.expect("sealed").rewritten(), 2);
    // Code from before the transition is still deployed, and writes plain text.
    let old: CqlRepository<plain::Member> = deployed.pool.repository();
    old.insert(&plain_member("late")).await.expect("stored");

    let (code, text) = deployed.refused::<sealed::Member>().await;
    assert_eq!(code, "MIGRATE_031", "{text}");
    assert!(
        text.starts_with("1 value(s) stored in members.email"),
        "{text}"
    );
    let check = deployed.check::<sealed::Member>().await;
    let check = check.expect_err("the step is still to take");
    assert!(check.to_string().contains("migrate run records: members"));

    let report = members.seal_stored(&ResealOptions::new()).await;
    assert_eq!(report.expect("sealed").rewritten(), 1);
    deployed.migrate::<sealed::Member>().await.expect("ended");
}

#[tokio::test]
async fn a_sealing_that_stops_goes_on_where_it_stopped() {
    let deployed = Deployed::plain(&["a", "b", "c"]).await;
    deployed
        .migrate::<sealing::Member>()
        .await
        .expect("entered");
    let members: CqlRepository<sealing::Member> = deployed.pool.repository();

    let stopped = ResealOptions::new().with_batch_size(1).with_max_batches(1);
    let first = members.seal_stored(&stopped).await.expect("sealed");

    assert!(!first.complete() && first.rewritten() <= 1, "{first:?}");
    let left = members.stored_plain().await.expect("counted");
    assert_eq!(left, 3 - first.rewritten());

    let rest = members.seal_stored(&ResealOptions::new()).await;
    let rest = rest.expect("sealed");
    assert_eq!(
        (rest.rewritten(), rest.is_clean()),
        (left, true),
        "{rest:?}"
    );
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_value_the_application_writes_beside_a_sealing_is_never_lost() {
    let ids: Vec<String> = (0..40).map(|at| format!("m{at:02}")).collect();
    let listed: Vec<&str> = ids.iter().map(String::as_str).collect();
    let deployed = Deployed::plain(&listed).await;
    deployed
        .migrate::<sealing::Member>()
        .await
        .expect("entered");
    let members: CqlRepository<sealing::Member> = deployed.pool.repository();
    let writes: CqlRepository<sealing::Member> = deployed.pool.repository();
    let revised = |id: &str| format!("revised-{id}@example.com");
    // Every member is rewritten by the application while the sealing pages over the table.
    let rewritten = ids.clone();
    let writer = tokio::spawn(async move {
        for id in rewritten.iter().rev() {
            let member = sealing::Member {
                tenant: "acme".to_owned(),
                id: id.clone(),
                email: Secret::new(format!("revised-{id}@example.com")),
            };
            writes.update(&member).await.expect("updated");
        }
    });

    let options = ResealOptions::new().with_batch_size(5);
    let report = members.seal_stored(&options).await.expect("sealed");
    writer.await.expect("the writer finished");

    // Whichever came first for a value, it is the application's that is stored.
    assert_eq!(report.failed(), 0, "{report:?}");
    let settled = members.seal_stored(&options).await.expect("sealed");
    assert_eq!(
        (settled.rewritten(), settled.failed()),
        (0, 0),
        "{settled:?}"
    );
    assert_eq!(members.stored_plain().await.expect("counted"), 0);
    for id in &ids {
        let found = members.find(&key(id)).await.expect("read");
        assert_eq!(found.expect("the member").email.expose(), &revised(id));
    }
}
