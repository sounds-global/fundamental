//! A model's `Secret` columns are moved to the keys they name today: `CqlRepository::stale`
//! counts the rows that are not there yet, and `CqlRepository::reseal` rewrites them; requires
//! Docker.

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::secrets::{Secret, SecretBytes, SecretJson, SecretString};
use fundamental_cql::{CqlRepository, CqlTtl};
use fundamental_db::{KeyedRepository, Repository, RepositoryReseal, ResealOptions, ResealReport};
use fundamental_encryption::{
    EncryptedBytes, EncryptionAlgorithm, KeyManager, KeyManagerBuilder, decode_envelope,
};
use fundamental_macros::Model;
use fundamental_test_containers::cql::{CqlKeyspace, CqlNode};

/// Every shape of `Secret` column a YCQL model stores, on a composite key.
#[derive(Clone, Debug, Model)]
#[model(cql, table = "vault_accounts")]
struct Account {
    #[model(partition_key)]
    tenant: String,
    #[model(clustering_key)]
    name: String,
    owner: String,
    #[model(encrypted = "pii")]
    api_token: SecretString,
    #[model(encrypted = "pii")]
    recovery: SecretBytes,
    #[model(encrypted = "notes")]
    codes: SecretJson<Vec<String>>,
}

/// The account as its model once was: its codes under a key of its own, `legacy`.
#[derive(Clone, Debug, Model)]
#[model(cql, table = "vault_accounts")]
struct FormerAccount {
    #[model(partition_key)]
    tenant: String,
    #[model(clustering_key)]
    name: String,
    owner: String,
    #[model(encrypted = "pii")]
    api_token: SecretString,
    #[model(encrypted = "pii")]
    recovery: SecretBytes,
    #[model(encrypted = "legacy")]
    codes: SecretJson<Vec<String>>,
}

/// The account `name` of the tenant `acme`.
fn account(name: &str) -> Account {
    Account {
        tenant: "acme".to_owned(),
        name: name.to_owned(),
        owner: format!("{name}@example.com"),
        api_token: Secret::new(format!("tok-{name}")),
        recovery: Secret::new(name.as_bytes().to_vec()),
        codes: Secret::new(vec![format!("code-{name}")]),
    }
}

/// The account `name` with another token: what the application writes beside a reseal.
fn revised(name: &str) -> Account {
    Account {
        api_token: Secret::new(format!("revised-{name}")),
        ..account(name)
    }
}

/// The first keys, and the key the codes were once under.
fn with_legacy() -> KeyManagerBuilder {
    first_keys().with_local_key("legacy", &[5; 32])
}

/// The key of the account `name`.
fn key(name: &str) -> (String, String) {
    ("acme".to_owned(), name.to_owned())
}

/// The secrets of an account, exposed.
fn exposed(account: &Account) -> (String, String, Vec<u8>, Vec<String>) {
    (
        account.name.clone(),
        account.api_token.expose().clone(),
        account.recovery.expose().clone(),
        account.codes.expose().clone(),
    )
}

/// The first version of the two keys the model names.
fn first_keys() -> KeyManagerBuilder {
    KeyManager::builder()
        .with_local_key("pii", &[1; 32])
        .with_local_key("notes", &[2; 32])
}

/// The second version of both keys, added to `keys`.
fn second_versions(keys: KeyManagerBuilder) -> KeyManagerBuilder {
    let algorithm = EncryptionAlgorithm::default();
    keys.with_key_version("pii", 2, &[3; 32], algorithm)
        .with_key_version("notes", 2, &[4; 32], algorithm)
}

/// Both versions of both keys: what is held while a key is rotated.
fn rotated() -> KeyManagerBuilder {
    second_versions(first_keys())
}

/// The second version of both keys and not the first: what is left once the old are retired.
fn retired() -> KeyManagerBuilder {
    second_versions(KeyManager::builder())
}

/// The accounts of `keyspace`, sealed and opened with `keys`.
fn accounts(keyspace: &CqlKeyspace, keys: KeyManagerBuilder) -> CqlRepository<Account> {
    let keys = Arc::new(keys.build().expect("a key manager"));
    keyspace.pool().repository().with_key_manager(keys)
}

/// A keyspace with the accounts `names`, stored under the first keys.
async fn a_vault_of(names: &[&str]) -> CqlKeyspace {
    let node = CqlNode::shared().await.expect("a YCQL node");
    let keyspace = CqlKeyspace::mint(node).await.expect("a test keyspace");
    let table = "CREATE TABLE vault_accounts (tenant text, name text, owner text, api_token text, \
                 recovery text, codes text, PRIMARY KEY (tenant, name))";
    let created = keyspace.session().inner().query_unpaged(table, &[]).await;
    created.expect("the table exists");
    let stored = accounts(&keyspace, first_keys());
    for name in names {
        stored.insert(&account(name)).await.expect("stored");
    }
    keyspace
}

/// What the table holds under `column` for the account `name`, and the seconds it has left.
async fn stored(keyspace: &CqlKeyspace, name: &str, column: &str) -> (String, Option<i64>) {
    let read = format!(
        "SELECT {column}, TTL({column}) FROM vault_accounts WHERE tenant = 'acme' AND name = ?"
    );
    let rows = keyspace
        .session()
        .inner()
        .query_unpaged(read, (name,))
        .await;
    let rows = rows.expect("read").into_rows_result().expect("rows");
    let mut rows = rows.rows::<(String, Option<i64>)>().expect("typed rows");
    rows.next().expect("one row").expect("a stored value")
}

/// The key and the version the envelope under `column` names, for the account `name`.
async fn envelope(keyspace: &CqlKeyspace, name: &str, column: &str) -> (String, u32) {
    let (stored, _) = stored(keyspace, name, column).await;
    let sealed: EncryptedBytes = decode_envelope(&stored).expect("an envelope");
    (sealed.key_id().to_owned(), sealed.key_version())
}

/// Replaces what the account `name` holds under `token` with `text`.
async fn plant(keyspace: &CqlKeyspace, name: &str, text: &str) {
    let write = "UPDATE vault_accounts SET api_token = ? WHERE tenant = 'acme' AND name = ?";
    let session = keyspace.session();
    let planted = session.inner().query_unpaged(write, (text, name)).await;
    planted.expect("planted");
}

/// Writes the revised account of every one of `names`, last first, as the application would.
async fn revise_all(writes: CqlRepository<Account>, names: Vec<String>) {
    for name in names.iter().rev() {
        writes.update(&revised(name)).await.expect("updated");
    }
}

/// What a report counted: the values rewritten, skipped and failed.
fn counted(report: &ResealReport) -> (u64, u64, u64) {
    (report.rewritten(), report.skipped(), report.failed())
}

#[tokio::test]
async fn a_reseal_moves_every_secret_to_the_current_version_and_the_old_one_is_retired() {
    let keyspace = a_vault_of(&["a", "b", "c"]).await;
    let current = accounts(&keyspace, first_keys()).stale().await;
    assert_eq!(current.expect("counted"), 0, "nothing is stale before");
    let rotated = accounts(&keyspace, rotated());
    assert_eq!(rotated.stale().await.expect("counted"), 3);

    let options = ResealOptions::new().with_batch_size(2);
    let report = rotated.reseal(&options).await.expect("resealed");

    // Three secrets a row.
    let done = (counted(&report), report.batches() >= 2, report.is_clean());
    assert_eq!(done, ((9, 0, 0), true, true), "{report:?}");
    assert_eq!(rotated.stale().await.expect("counted"), 0);
    let mut named = Vec::new();
    for column in ["api_token", "recovery", "codes"] {
        named.push(envelope(&keyspace, "a", column).await);
    }
    let pii = ("pii".to_owned(), 2);
    assert_eq!(named, [pii.clone(), pii, ("notes".to_owned(), 2)]);

    let retired = accounts(&keyspace, retired());
    for name in ["a", "b", "c"] {
        let found = retired.find(&key(name)).await;
        let found = found.expect("every value opens without the old versions");
        assert_eq!(found.as_ref().map(exposed), Some(exposed(&account(name))));
    }
}

#[tokio::test]
async fn a_reseal_moves_a_value_to_the_key_its_column_names_now() {
    let keyspace = a_vault_of(&[]).await;
    let ours = account("a");
    let former = FormerAccount {
        tenant: ours.tenant.clone(),
        name: ours.name.clone(),
        owner: ours.owner.clone(),
        api_token: ours.api_token.clone(),
        recovery: ours.recovery.clone(),
        codes: ours.codes.clone(),
    };
    let keys = Arc::new(with_legacy().build().expect("a key manager"));
    let formerly: CqlRepository<FormerAccount> = keyspace.pool().repository();
    let formerly = formerly.with_key_manager(keys);
    formerly
        .insert(&former)
        .await
        .expect("stored under the former key");
    let named = envelope(&keyspace, "a", "codes").await;
    assert_eq!(named, ("legacy".to_owned(), 1));
    let accounts_now = accounts(&keyspace, with_legacy());
    assert_eq!(accounts_now.stale().await.expect("counted"), 1);

    let report = accounts_now.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!(counted(&report), (1, 0, 0), "{report:?}");
    let named = envelope(&keyspace, "a", "codes").await;
    assert_eq!(named, ("notes".to_owned(), 1));
    // The former key is no longer held.
    let without_legacy = accounts(&keyspace, first_keys());
    assert_eq!(without_legacy.stale().await.expect("counted"), 0);
    let found = without_legacy.find(&key("a")).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ours)));
}

#[tokio::test]
async fn a_second_reseal_finds_nothing_and_writes_nothing() {
    let keyspace = a_vault_of(&["a", "b"]).await;
    let rotated = accounts(&keyspace, rotated());
    let options = ResealOptions::new();
    let first = RepositoryReseal::reseal(&rotated, &options).await;
    assert_eq!(counted(&first.expect("resealed")), (6, 0, 0));
    let before = stored(&keyspace, "a", "api_token").await;

    let again = RepositoryReseal::reseal(&rotated, &options).await;
    let again = again.expect("resealed");

    assert_eq!(counted(&again), (0, 0, 0), "{again:?}");
    assert!(again.is_clean());
    let after = stored(&keyspace, "a", "api_token").await;
    assert_eq!(before, after, "a current value is not sealed again");
    let stale = RepositoryReseal::stale(&rotated).await;
    assert_eq!(stale.expect("counted"), 0);
}

#[tokio::test]
async fn a_reseal_stopped_after_a_batch_goes_on_with_what_is_left() {
    let keyspace = a_vault_of(&["a", "b", "c"]).await;
    let rotated = accounts(&keyspace, rotated());

    let stopped = ResealOptions::new().with_batch_size(1).with_max_batches(1);
    let first = rotated.reseal(&stopped).await.expect("resealed");

    // A page holds one row at most, so two rows at least are left.
    assert!(first.rewritten() <= 3 && first.failed() == 0, "{first:?}");
    assert_eq!(first.batches(), 1);
    assert!(!first.complete(), "stopped by its bound");
    let left = rotated.stale().await.expect("counted");
    assert_eq!(left * 3, 9 - first.rewritten());

    let rest = rotated.reseal(&ResealOptions::new()).await;
    let rest = rest.expect("resealed");

    assert_eq!(rest.rewritten(), left * 3, "{rest:?}");
    assert!(rest.is_clean());
    assert_eq!(rotated.stale().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_write_beside_a_reseal_is_never_lost() {
    let names: Vec<String> = (0..40).map(|at| format!("n{at:02}")).collect();
    let listed: Vec<&str> = names.iter().map(String::as_str).collect();
    let keyspace = a_vault_of(&listed).await;
    let writes = accounts(&keyspace, rotated());
    let rotated = accounts(&keyspace, rotated());
    // Every account is rewritten by the application while the reseal pages over the table.
    let writer = tokio::spawn(revise_all(writes, names.clone()));

    let options = ResealOptions::new().with_batch_size(5);
    let report = rotated.reseal(&options).await.expect("resealed");
    writer.await.expect("the writer finished");

    // Whichever came first for a value, it is the application's that is stored.
    assert_eq!(report.failed(), 0, "{report:?}");
    let settled = rotated.reseal(&options).await.expect("resealed");
    assert_eq!(settled.failed(), 0, "{settled:?}");
    assert_eq!(rotated.stale().await.expect("counted"), 0);
    let retired = accounts(&keyspace, retired());
    for name in &names {
        let found = retired.find(&key(name)).await.expect("read");
        assert_eq!(found.as_ref().map(exposed), Some(exposed(&revised(name))));
    }
}

#[tokio::test]
async fn a_value_under_a_key_that_is_not_held_is_reported_and_left_as_it_is() {
    let keyspace = a_vault_of(&["a", "b"]).await;
    let before = stored(&keyspace, "a", "api_token").await;
    // The first version of `pii` is gone; both versions of `notes` are held.
    let algorithm = EncryptionAlgorithm::default();
    let keys = KeyManager::builder()
        .with_key_version("pii", 2, &[3; 32], algorithm)
        .with_local_key("notes", &[2; 32])
        .with_key_version("notes", 2, &[4; 32], algorithm);
    let without_old_pii = accounts(&keyspace, keys);
    assert_eq!(without_old_pii.stale().await.expect("counted"), 2);

    let report = without_old_pii.reseal(&ResealOptions::new()).await;
    let report = report.expect("a key that is not held does not stop the run");

    let done = (counted(&report), report.complete(), report.is_clean());
    assert_eq!(done, ((2, 0, 4), true, false), "{report:?}");
    let not_held: Vec<_> = report.not_held().iter().collect();
    assert_eq!(not_held, [(&("pii".to_owned(), 1), &4)]);
    let after = stored(&keyspace, "a", "api_token").await;
    let left = (after, without_old_pii.stale().await.expect("counted"));
    assert_eq!(left, (before, 2), "left as it was");
    let named = envelope(&keyspace, "b", "codes").await;
    assert_eq!(named, ("notes".to_owned(), 2));
}

#[tokio::test]
async fn a_value_that_does_not_open_is_reported_and_left_as_it_is() {
    let keyspace = a_vault_of(&["a", "b", "c"]).await;
    // `a` holds no envelope, and `b` holds the envelope sealed for `c`.
    let (another, _) = stored(&keyspace, "c", "api_token").await;
    plant(&keyspace, "a", "not an envelope").await;
    plant(&keyspace, "b", &another).await;
    let rotated = accounts(&keyspace, rotated());

    let report = rotated.reseal(&ResealOptions::new()).await;
    let report = report.expect("a value that does not open does not stop the run");

    // Every other secret of the three rows is rewritten.
    assert_eq!(
        (counted(&report), report.refused()),
        ((7, 0, 2), 2),
        "{report:?}"
    );
    let left = [
        stored(&keyspace, "a", "api_token").await.0,
        stored(&keyspace, "b", "api_token").await.0,
    ];
    assert_eq!(left, ["not an envelope".to_owned(), another]);
    assert_eq!(rotated.stale().await.expect("counted"), 2);
}

#[tokio::test]
async fn a_resealed_value_keeps_the_time_it_had_left_to_live() {
    let keyspace = a_vault_of(&["a"]).await;
    let first = accounts(&keyspace, first_keys());
    first
        .insert_with_ttl(&account("b"), 3600)
        .await
        .expect("stored");
    let rotated = accounts(&keyspace, rotated());

    let report = rotated.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!(counted(&report), (6, 0, 0), "{report:?}");
    let (_, forever) = stored(&keyspace, "a", "api_token").await;
    assert_eq!(forever, None, "a value that did not expire still does not");
    let (_, left) = stored(&keyspace, "b", "api_token").await;
    let left = left.expect("a value that expired still does");
    assert!((1..=3600).contains(&left), "{left}");
    assert_eq!(
        envelope(&keyspace, "b", "api_token").await,
        ("pii".to_owned(), 2)
    );
}

#[tokio::test]
async fn a_reseal_needs_a_repository_that_holds_the_keys_the_columns_name() {
    let keyspace = a_vault_of(&["a"]).await;
    let options = ResealOptions::new();

    let keyless: CqlRepository<Account> = keyspace.pool().repository();
    let refused = keyless.stale().await.expect_err("no key manager");
    assert_eq!(refused.error_code(), "CQL_021");
    let refused = keyless.reseal(&options).await.expect_err("no key manager");
    assert_eq!(refused.error_code(), "CQL_021");

    let only_notes = KeyManager::builder().with_local_key("notes", &[2; 32]);
    let without_pii = accounts(&keyspace, only_notes);
    let refused = without_pii.reseal(&options).await.expect_err("no pii key");
    assert_eq!(refused.error_code(), "CQL_021");
    assert_eq!(
        envelope(&keyspace, "a", "api_token").await,
        ("pii".to_owned(), 1)
    );
}
