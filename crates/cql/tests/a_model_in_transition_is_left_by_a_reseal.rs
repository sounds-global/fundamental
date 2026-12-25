//! `CqlRepository::stale` and `CqlRepository::reseal`, the calls behind `fun keys stale` and
//! `fun keys reseal`, leave alone what another run converts: a column being sealed or
//! unsealed where it is, and every column of a model that is rebinding; requires Docker.

use std::sync::Arc;

use fundamental_core::secrets::{Secret, SecretString};
use fundamental_cql::CqlRepository;
use fundamental_db::{Repository, ResealOptions};
use fundamental_encryption::{EncryptionAlgorithm, KeyManager};
use fundamental_macros::Model;
use fundamental_test_containers::cql::{CqlKeyspace, CqlNode};

/// The account as first stored: a token encrypted, a note in plain text.
#[derive(Clone, Debug, Model)]
#[model(cql, table = "accounts")]
struct Account {
    #[model(partition_key)]
    id: String,
    region: String,
    #[model(encrypted = "pii")]
    api_token: SecretString,
    // Out of what the token is sealed to, as a column must be before it is sealed in place.
    #[model(unbound)]
    note: String,
}

/// The account while its note is sealed where it is.
#[derive(Clone, Debug, Model)]
#[model(cql, table = "accounts")]
struct SealingAccount {
    #[model(partition_key)]
    id: String,
    region: String,
    #[model(encrypted = "pii")]
    api_token: SecretString,
    #[model(encrypted = "pii", sealing)]
    note: SecretString,
}

/// The account while the region leaves what its token is sealed to.
#[derive(Clone, Debug, Model)]
#[model(cql, table = "accounts")]
struct RebindingAccount {
    #[model(partition_key)]
    id: String,
    #[model(unbound, rebinding)]
    region: String,
    #[model(encrypted = "pii")]
    api_token: SecretString,
    // Out of what the token is sealed to, as a column must be before it is sealed in place.
    #[model(unbound)]
    note: String,
}

/// Both versions of the key: what is held while it is rotated.
fn rotated() -> Arc<KeyManager> {
    let keys = KeyManager::builder()
        .with_local_key("pii", &[1; 32])
        .with_key_version("pii", 2, &[3; 32], EncryptionAlgorithm::default());
    Arc::new(keys.build().expect("a key manager"))
}

/// A keyspace with two accounts, their tokens under the first version of the key.
async fn accounts() -> CqlKeyspace {
    let node = CqlNode::shared().await.expect("a YCQL node");
    let keyspace = CqlKeyspace::mint(node).await.expect("a test keyspace");
    let table =
        "CREATE TABLE accounts (id text PRIMARY KEY, region text, api_token text, note text)";
    let created = keyspace.session().inner().query_unpaged(table, &[]).await;
    created.expect("the table exists");
    let first = KeyManager::builder().with_local_key("pii", &[1; 32]);
    let first = Arc::new(first.build().expect("a key manager"));
    let stored: CqlRepository<Account> = keyspace.pool().repository();
    let stored = stored.with_key_manager(first);
    for id in ["a", "b"] {
        let account = Account {
            id: id.to_owned(),
            region: "eu".to_owned(),
            api_token: Secret::new(format!("tok-{id}")),
            note: format!("note-{id}"),
        };
        stored.insert(&account).await.expect("stored");
    }
    keyspace
}

/// What the table holds under `column` for the account `a`.
async fn stored(keyspace: &CqlKeyspace, column: &str) -> String {
    let read = format!("SELECT {column} FROM accounts WHERE id = 'a'");
    let session = keyspace.session();
    let rows = session.inner().query_unpaged(read, &[]).await;
    let rows = rows.expect("read").into_rows_result().expect("rows");
    let mut rows = rows.rows::<(String,)>().expect("typed rows");
    rows.next().expect("one row").expect("a stored value").0
}

#[tokio::test]
async fn a_reseal_moves_the_settled_columns_and_leaves_the_one_being_sealed() {
    let keyspace = accounts().await;
    let sealing: CqlRepository<SealingAccount> = keyspace.pool().repository();
    let sealing = sealing.with_key_manager(rotated());

    // The plain notes are neither stale nor a failure: only the tokens are counted.
    assert_eq!(sealing.stale().await.expect("counted"), 2);
    let report = sealing.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!((report.rewritten(), report.failed()), (2, 0), "{report:?}");
    assert!(report.is_clean());
    assert_eq!(
        stored(&keyspace, "note").await,
        "note-a",
        "left to seal_stored"
    );
    assert_eq!(sealing.stale().await.expect("counted"), 0);
    assert_eq!(sealing.stored_plain().await.expect("counted"), 2);
}

#[tokio::test]
async fn a_reseal_leaves_every_column_of_a_model_that_is_rebinding() {
    let keyspace = accounts().await;
    let rebinding: CqlRepository<RebindingAccount> = keyspace.pool().repository();
    let rebinding = rebinding.with_key_manager(rotated());
    let before = stored(&keyspace, "api_token").await;

    // Sealed to the columns before, the tokens would not open for a reseal: it stands aside.
    assert_eq!(rebinding.stale().await.expect("counted"), 0);
    let report = rebinding.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!((report.rewritten(), report.failed()), (0, 0), "{report:?}");
    assert!(report.complete());
    assert_eq!(stored(&keyspace, "api_token").await, before);
    // The rebinding seals each value under the key's current version as it goes.
    let rebound = rebinding.rebind(&ResealOptions::new()).await;
    assert_eq!(rebound.expect("rebound").rewritten(), 2);
    assert!(
        stored(&keyspace, "api_token")
            .await
            .contains("\"key_version\":2")
    );
}
