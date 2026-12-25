//! A YCQL keyspace deployed before the migrator recorded what its tables encrypt is adopted
//! by its next migrate run: each table is recorded as its model declares it, a column
//! declared encrypted that holds plain text is refused, and from then on the record is what
//! a change of the models is held to; requires Docker.

#![cfg(not(target_arch = "wasm32"))]
// The runner's nested futures exceed rustc's default layout depth.
#![recursion_limit = "256"]

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::CqlDb;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_cql::migration::SealRecords;
use fundamental_cql::runner::CqlMigrator;
use fundamental_cql::{CqlPool, CqlRepository};
use fundamental_db::migration::{
    Lints, MigrationConfig, MigrationError, MigrationGuard, ModelSchema, StoredAs,
};
use fundamental_db::{KeyedRepository, Repository, ResealOptions};
use fundamental_db_migrator::{MigrateRunner, MigrationCheck};
use fundamental_encryption::KeyManager;
use fundamental_macros::Model;
use fundamental_test_containers::cql::{CqlKeyspace, CqlNode};
use tempfile::TempDir;

/// The member with its address in plain text.
mod plain {
    use super::Model;

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        pub region: String,
        pub email: String,
    }
}

/// The member with its address being sealed where it is.
mod sealing {
    use super::{Model, SecretString};

    #[derive(Clone, Debug, Model)]
    #[model(cql, table = "members")]
    pub struct Member {
        #[model(partition_key)]
        pub tenant: String,
        #[model(clustering_key)]
        pub id: String,
        pub region: String,
        #[model(encrypted = "pii", sealing)]
        pub email: SecretString,
    }
}

/// The member with its address encrypted, sealed to the key and the region.
mod sealed {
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

/// The encrypted member with the region out of what the address is sealed to.
mod unbound {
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

const CREATED: &str = "CREATE TABLE members (tenant text, id text, region text, email text, \
                       PRIMARY KEY ((tenant), id));";

fn guard() -> MigrationGuard {
    MigrationGuard::new(1_000, Lints::default(), &[])
}

fn key(id: &str) -> (String, String) {
    ("acme".to_owned(), id.to_owned())
}

/// A keyspace as a migrator from before the records left it: its migration applied and in
/// the ledger, and no record of what its table encrypts.
struct Existing {
    _keyspace: CqlKeyspace,
    pool: CqlPool,
    dir: TempDir,
}

impl Existing {
    async fn deployment() -> Self {
        let node = CqlNode::shared().await.expect("a YCQL node");
        let keyspace = CqlKeyspace::mint(node).await.expect("a test keyspace");
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let keys = Arc::new(keys.build().expect("a key manager"));
        let pool = keyspace.pool().clone().with_key_manager(keys);
        let dir = TempDir::new().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("cql")).expect("migration dir");
        std::fs::write(dir.path().join("cql/0001_members.up.cql"), CREATED).expect("a file");
        let before = CqlMigrator::new(guard());
        let applied = before.apply_all(&pool, &[("0001_members", CREATED)]).await;
        assert_eq!(applied.expect("applied"), ["0001_members"]);
        let records = SealRecords::read(&pool).await.expect("read");
        assert!(records.is_empty(), "no record is kept yet");
        Self {
            _keyspace: keyspace,
            pool,
            dir,
        }
    }

    /// The deployment holding an encrypted member, as its code stored it.
    async fn encrypted() -> Self {
        let existing = Self::deployment().await;
        let members: CqlRepository<sealed::Member> = existing.pool.repository();
        let member = sealed::Member {
            tenant: "acme".to_owned(),
            id: "a".to_owned(),
            region: "eu".to_owned(),
            email: Secret::new("a@example.com".to_owned()),
        };
        members.insert(&member).await.expect("stored");
        existing
    }

    fn runner<M: ModelSchema<CqlDb>>(&self) -> MigrateRunner {
        MigrateRunner::new(
            MigrationConfig {
                migrations_dir: self.dir.path().to_path_buf(),
                environment: "test".to_string(),
                is_protected: false,
            },
            guard(),
        )
        .cql_model::<M>()
    }

    async fn migrate<M: ModelSchema<CqlDb>>(&self) -> Result<Vec<String>, MigrationError> {
        self.runner::<M>().apply_cql(&self.pool).await
    }

    async fn check<M: ModelSchema<CqlDb>>(&self) -> Result<MigrationCheck, MigrationError> {
        self.runner::<M>().check_cql(&self.pool).await
    }
}

#[tokio::test]
async fn the_next_migrate_run_records_an_existing_table_as_its_model_declares_it() {
    let existing = Existing::encrypted().await;

    // Until then the check says a migrate run is due, and names the table.
    let due = existing.check::<sealed::Member>().await;
    let due = due.expect_err("a record is still to write");
    assert_eq!(due.error_code(), "MIGRATE_008");
    assert!(
        due.to_string().contains("migrate run records: members"),
        "{due}"
    );
    let pending = existing.runner::<sealed::Member>();
    let pending = pending.assert_no_pending_cql(&existing.pool).await;
    assert_eq!(
        pending.expect_err("still to write").error_code(),
        "MIGRATE_008"
    );

    let applied = existing.migrate::<sealed::Member>().await.expect("adopted");
    assert!(applied.is_empty(), "no file was left to apply");

    let records = SealRecords::read(&existing.pool).await.expect("read");
    let record = records.get("members").expect("the table's record");
    assert_eq!(record.stored_as("email"), StoredAs::Sealed);
    let bound: Vec<&str> = record
        .bound()
        .expect("bound")
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(bound, ["id", "region", "tenant"]);
    let check = existing.check::<sealed::Member>().await.expect("checked");
    assert!(!check.has_unapplied(), "{}", check.summary());
    assert!(check.drift.is_empty(), "{:?}", check.drift);
    let none_pending = existing.runner::<sealed::Member>();
    let none_pending = none_pending.assert_no_pending_cql(&existing.pool).await;
    none_pending.expect("recorded, and no drift");
    let again = existing
        .migrate::<sealed::Member>()
        .await
        .expect("migrated");
    assert!(again.is_empty());

    // From here the record is what the models are held to.
    let refused = existing
        .migrate::<plain::Member>()
        .await
        .expect_err("refused");
    assert_eq!(refused.error_code(), "MIGRATE_030", "{refused}");
    let refused = existing.migrate::<unbound::Member>().await;
    let refused = refused.expect_err("refused");
    assert_eq!(refused.error_code(), "MIGRATE_033", "{refused}");
    let members: CqlRepository<sealed::Member> = existing.pool.repository();
    let found = members.find(&key("a")).await.expect("read");
    assert_eq!(found.expect("the member").email.expose(), "a@example.com");
}

#[tokio::test]
async fn a_table_is_not_adopted_as_encrypted_while_a_column_holds_plain_text() {
    let existing = Existing::deployment().await;
    let members: CqlRepository<plain::Member> = existing.pool.repository();
    for id in ["a", "b"] {
        let member = plain::Member {
            tenant: "acme".to_owned(),
            id: id.to_owned(),
            region: "eu".to_owned(),
            email: format!("{id}@example.com"),
        };
        members.insert(&member).await.expect("stored");
    }

    // The model became encrypted in the release that brought the records.
    let refused = existing.migrate::<sealed::Member>().await;
    let refused = refused.expect_err("refused");

    assert_eq!(refused.error_code(), "MIGRATE_035", "{refused}");
    let text = refused.to_string();
    assert!(
        text.starts_with("2 value(s) stored in members.email are not ciphertext"),
        "{text}"
    );
    assert!(text.contains("mark it `sealing`"), "{text}");
    let records = SealRecords::read(&existing.pool).await.expect("read");
    assert!(records.is_empty(), "nothing was recorded");

    // The route it names: adopted as a column in transition, sealed, then encrypted.
    existing
        .migrate::<sealing::Member>()
        .await
        .expect("adopted");
    let sealing: CqlRepository<sealing::Member> = existing.pool.repository();
    let report = sealing.seal_stored(&ResealOptions::new()).await;
    assert_eq!(report.expect("sealed").rewritten(), 2);
    existing.migrate::<sealed::Member>().await.expect("ended");
    let members: CqlRepository<sealed::Member> = existing.pool.repository();
    let found = members.find(&key("b")).await.expect("read");
    assert_eq!(found.expect("the member").email.expose(), "b@example.com");
}

#[tokio::test]
async fn an_adoption_takes_the_binding_and_a_plain_column_as_the_model_declares_them() {
    // What no record says, nothing refuses: a model that changed what its ciphertexts are
    // sealed to in the release that brought the records is adopted as it is, and its stored
    // values no longer open. The release that adopts must change nothing else.
    let existing = Existing::encrypted().await;

    existing
        .migrate::<unbound::Member>()
        .await
        .expect("adopted");

    let records = SealRecords::read(&existing.pool).await.expect("read");
    let record = records.get("members").expect("the table's record");
    let bound: Vec<&str> = record
        .bound()
        .expect("bound")
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(bound, ["id", "tenant"]);
    let members: CqlRepository<unbound::Member> = existing.pool.repository();
    assert!(
        members.find(&key("a")).await.is_err(),
        "sealed to the region too"
    );
    // The record now says what is not so, and holds the models to it.
    let back = existing
        .migrate::<sealed::Member>()
        .await
        .expect_err("refused");
    assert_eq!(back.error_code(), "MIGRATE_033", "{back}");
}
