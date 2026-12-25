//! A model's `Secret` columns are moved to the keys they name today: `SqlRepository::stale`
//! counts the rows that are not there yet, and `SqlRepository::reseal` rewrites them; requires
//! Docker.

use std::sync::Arc;
use std::time::Duration;

use fundamental_core::Error as _;
use fundamental_core::secrets::{Secret, SecretBytes, SecretJson, SecretString};
use fundamental_db::{
    DatabaseError, IsolationLevel, Repository, RepositoryReseal, RepositoryTransaction as _,
    ResealOptions, ResealReport,
};
use fundamental_encryption::{
    EncryptedBytes, EncryptionAlgorithm, KeyManager, KeyManagerBuilder, decode_envelope,
};
use fundamental_macros::Model;
use fundamental_sql::{SqlPool, SqlRepository};
use fundamental_test_containers::sql::SqlSchema;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::sleep;

/// Every shape of `Secret` column a YSQL model stores, on a composite key, soft-deletable.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "vault_accounts", soft_delete)]
struct Account {
    #[model(id)]
    tenant: String,
    #[model(id)]
    name: String,
    owner: String,
    #[model(encrypted = "pii")]
    token: SecretString,
    #[model(encrypted = "pii")]
    recovery: SecretBytes,
    #[model(encrypted = "pii")]
    codes: SecretJson<Vec<String>>,
    #[model(encrypted = "notes")]
    note: Option<SecretString>,
}

/// The account as its model once was: its note under a key of its own, `legacy`.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "vault_accounts", soft_delete)]
struct FormerAccount {
    #[model(id)]
    tenant: String,
    #[model(id)]
    name: String,
    owner: String,
    #[model(encrypted = "pii")]
    token: SecretString,
    #[model(encrypted = "pii")]
    recovery: SecretBytes,
    #[model(encrypted = "pii")]
    codes: SecretJson<Vec<String>>,
    #[model(encrypted = "legacy")]
    note: Option<SecretString>,
}

/// The account `name` of the tenant `acme`, with a note.
fn account(name: &str) -> Account {
    Account {
        tenant: "acme".to_owned(),
        name: name.to_owned(),
        owner: format!("{name}@example.com"),
        token: Secret::new(format!("tok-{name}")),
        recovery: Secret::new(name.as_bytes().to_vec()),
        codes: Secret::new(vec![format!("code-{name}")]),
        note: Some(Secret::new(format!("note-{name}"))),
    }
}

/// The secrets of an account, exposed.
fn exposed(account: &Account) -> (String, String, Vec<u8>, Vec<String>, Option<String>) {
    (
        account.name.clone(),
        account.token.expose().clone(),
        account.recovery.expose().clone(),
        account.codes.expose().clone(),
        account.note.as_ref().map(|note| note.expose().clone()),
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

/// A pool on `schema` that seals and opens with `keys`.
fn with(schema: &SqlSchema, keys: KeyManagerBuilder) -> SqlPool {
    let keys = Arc::new(keys.build().expect("a key manager"));
    schema.pool().clone().with_key_manager(keys)
}

/// The accounts of `schema`, sealed and opened with `keys`.
fn accounts(schema: &SqlSchema, keys: KeyManagerBuilder) -> SqlRepository<Account> {
    with(schema, keys).repository()
}

/// Both versions of both keys: what is held while a key is rotated.
fn rotated() -> KeyManagerBuilder {
    second_versions(first_keys())
}

/// The second version of both keys and not the first: what is left once the old are retired.
fn retired() -> KeyManagerBuilder {
    second_versions(KeyManager::builder())
}

/// The first keys, and the key the note was once under.
fn with_legacy() -> KeyManagerBuilder {
    first_keys().with_local_key("legacy", &[5; 32])
}

/// Another transaction that writes `revised` and commits two seconds later: the handle of
/// its task, once the row is written and not yet committed.
async fn a_slow_write_of(
    pool: &SqlPool,
    revised: &Account,
) -> JoinHandle<Result<(), DatabaseError>> {
    let (wrote, mut written) = mpsc::channel(1);
    let (pool, revised) = (pool.clone(), revised.clone());
    let writer = tokio::spawn(async move {
        let level = IsolationLevel::ReadCommitted;
        pool.transaction(level, async |tx| {
            tx.update(&revised).await?;
            let _ = wrote.send(()).await;
            sleep(Duration::from_secs(2)).await;
            Ok::<_, DatabaseError>(())
        })
        .await
    });
    written.recv().await.expect("the other transaction wrote");
    writer
}

/// Marks the account `name` deleted, or takes the mark away.
async fn mark(schema: &SqlSchema, name: &str, deleted: bool) {
    let key = ("acme".to_owned(), name.to_owned());
    let marked = schema
        .pool()
        .transaction(IsolationLevel::ReadCommitted, async |tx| {
            if deleted {
                tx.soft_delete_by_key::<Account>(&key).await
            } else {
                tx.restore_by_key::<Account>(&key).await
            }
        })
        .await;
    assert!(marked.expect("the mark is written"));
}

/// A schema with the accounts `names`, stored under the first keys.
async fn a_vault_of(names: &[&str]) -> SqlSchema {
    let schema = SqlSchema::mint().await.expect("a test schema");
    schema
        .pool()
        .execute_ddl(
            "CREATE TABLE IF NOT EXISTS vault_accounts (tenant TEXT NOT NULL, name TEXT NOT NULL, \
             owner TEXT NOT NULL, token TEXT NOT NULL, recovery TEXT NOT NULL, \
             codes TEXT NOT NULL, note TEXT, deleted_at TIMESTAMPTZ, \
             PRIMARY KEY ((tenant) HASH, name ASC))",
        )
        .await
        .expect("the table exists");
    let stored = accounts(&schema, first_keys());
    for name in names {
        stored.insert(&account(name)).await.expect("stored");
    }
    schema
}

/// What the table holds under `column` for the account `name`.
async fn stored(schema: &SqlSchema, name: &str, column: &str) -> String {
    let read = format!("SELECT {column} FROM vault_accounts WHERE name = '{name}'");
    let row = schema.pool().fetch_one(&read).await.expect("the row");
    sqlx::Row::try_get(&row, column).expect("a stored value")
}

/// The key and the version the envelope under `column` names, for the account `name`.
async fn envelope(schema: &SqlSchema, name: &str, column: &str) -> (String, u32) {
    let stored = stored(schema, name, column).await;
    let sealed: EncryptedBytes = decode_envelope(&stored).expect("an envelope");
    (sealed.key_id().to_owned(), sealed.key_version())
}

/// What a report counted: the values rewritten, skipped and failed.
fn counted(report: &ResealReport) -> (u64, u64, u64) {
    (report.rewritten(), report.skipped(), report.failed())
}

#[tokio::test]
async fn a_reseal_moves_every_secret_to_the_current_version_and_the_old_one_is_retired() {
    let schema = a_vault_of(&["a", "b", "c"]).await;
    let current = accounts(&schema, first_keys()).stale().await;
    assert_eq!(current.expect("counted"), 0, "nothing is stale before");
    let rotated = accounts(&schema, rotated());
    assert_eq!(rotated.stale().await.expect("counted"), 3);

    let options = ResealOptions::new().with_batch_size(2);
    let report = rotated.reseal(&options).await.expect("resealed");

    // Four secrets a row, two rows a batch.
    let done = (counted(&report), report.batches(), report.is_clean());
    assert_eq!(done, ((12, 0, 0), 2, true), "{report:?}");
    assert_eq!(rotated.stale().await.expect("counted"), 0);
    let mut named = Vec::new();
    for column in ["token", "recovery", "codes", "note"] {
        named.push(envelope(&schema, "a", column).await);
    }
    let pii = ("pii".to_owned(), 2);
    let expected = [pii.clone(), pii.clone(), pii, ("notes".to_owned(), 2)];
    assert_eq!(named, expected);

    let retired = accounts(&schema, retired());
    for name in ["a", "b", "c"] {
        let key = ("acme".to_owned(), name.to_owned());
        let found = retired.find_by_key(&key).await;
        let found = found.expect("every value opens without the old versions");
        assert_eq!(found.as_ref().map(exposed), Some(exposed(&account(name))));
    }
}

#[tokio::test]
async fn a_reseal_moves_a_value_to_the_key_its_column_names_now() {
    let schema = a_vault_of(&[]).await;
    let ours = account("a");
    let former = FormerAccount {
        tenant: ours.tenant.clone(),
        name: ours.name.clone(),
        owner: ours.owner.clone(),
        token: ours.token.clone(),
        recovery: ours.recovery.clone(),
        codes: ours.codes.clone(),
        note: ours.note.clone(),
    };
    let formerly: SqlRepository<FormerAccount> = with(&schema, with_legacy()).repository();
    formerly
        .insert(&former)
        .await
        .expect("stored under the former key");
    assert_eq!(
        envelope(&schema, "a", "note").await,
        ("legacy".to_owned(), 1)
    );
    let accounts_now = accounts(&schema, with_legacy());
    assert_eq!(accounts_now.stale().await.expect("counted"), 1);

    let report = accounts_now.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!(counted(&report), (1, 0, 0), "{report:?}");
    assert_eq!(
        envelope(&schema, "a", "note").await,
        ("notes".to_owned(), 1)
    );
    // The former key is no longer held.
    let without_legacy = accounts(&schema, first_keys());
    assert_eq!(without_legacy.stale().await.expect("counted"), 0);
    let key = ("acme".to_owned(), "a".to_owned());
    let found = without_legacy.find_by_key(&key).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ours)));
}

#[tokio::test]
async fn a_second_reseal_finds_nothing_and_writes_nothing() {
    let schema = a_vault_of(&["a", "b"]).await;
    let rotated = accounts(&schema, rotated());
    let options = ResealOptions::new();
    let first = RepositoryReseal::reseal(&rotated, &options).await;
    assert_eq!(counted(&first.expect("resealed")), (8, 0, 0));
    let before = stored(&schema, "a", "token").await;

    let again = RepositoryReseal::reseal(&rotated, &options).await;
    let again = again.expect("resealed");

    let done = (counted(&again), again.batches(), again.is_clean());
    assert_eq!(done, ((0, 0, 0), 0, true), "{again:?}");
    let after = stored(&schema, "a", "token").await;
    assert_eq!(before, after, "a current value is not sealed again");
    let stale = RepositoryReseal::stale(&rotated).await;
    assert_eq!(stale.expect("counted"), 0);
}

#[tokio::test]
async fn a_reseal_stopped_after_a_batch_goes_on_where_it_stopped() {
    let schema = a_vault_of(&["a", "b", "c"]).await;
    let rotated = accounts(&schema, rotated());

    let stopped = ResealOptions::new().with_batch_size(1).with_max_batches(2);
    let first = rotated.reseal(&stopped).await.expect("resealed");

    let done = (counted(&first), first.complete());
    assert_eq!(done, ((8, 0, 0), false), "stopped by its bound: {first:?}");
    assert_eq!(rotated.stale().await.expect("counted"), 1);

    let rest = rotated.reseal(&ResealOptions::new()).await;
    let rest = rest.expect("resealed");

    assert_eq!(counted(&rest), (4, 0, 0), "{rest:?}");
    assert!(rest.is_clean());
    assert_eq!(rotated.stale().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_row_another_transaction_changes_first_is_left_to_that_write() {
    let schema = a_vault_of(&["a", "b"]).await;
    let pool = with(&schema, rotated());
    let revised = Account {
        token: Secret::new("revised".to_owned()),
        ..account("a")
    };
    // Another transaction rewrites `a` and commits only after the reseal has read it.
    let writer = a_slow_write_of(&pool, &revised).await;

    let rotated: SqlRepository<Account> = pool.repository();
    let report = rotated.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");
    writer
        .await
        .expect("joined")
        .expect("the other write commits");

    // `a` held its four old envelopes when it was read, and none when it was written.
    assert_eq!(counted(&report), (4, 4, 0), "{report:?}");
    assert!(report.is_clean());
    let key = ("acme".to_owned(), "a".to_owned());
    let retired = accounts(&schema, retired());
    let found = retired.find_by_key(&key).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&revised)));
    assert_eq!(rotated.stale().await.expect("counted"), 0);
}

#[tokio::test]
async fn a_value_under_a_key_that_is_not_held_is_reported_and_left_as_it_is() {
    let schema = a_vault_of(&["a", "b"]).await;
    let before = stored(&schema, "a", "token").await;
    // The first version of `pii` is gone; both versions of `notes` are held.
    let algorithm = EncryptionAlgorithm::default();
    let keys = KeyManager::builder()
        .with_key_version("pii", 2, &[3; 32], algorithm)
        .with_local_key("notes", &[2; 32])
        .with_key_version("notes", 2, &[4; 32], algorithm);
    let without_old_pii = accounts(&schema, keys);
    assert_eq!(without_old_pii.stale().await.expect("counted"), 2);

    let report = without_old_pii.reseal(&ResealOptions::new()).await;
    let report = report.expect("a key that is not held does not stop the run");

    let done = (counted(&report), report.complete(), report.is_clean());
    assert_eq!(done, ((2, 0, 6), true, false), "{report:?}");
    let not_held: Vec<_> = report.not_held().iter().collect();
    assert_eq!(not_held, [(&("pii".to_owned(), 1), &6)]);
    let after = stored(&schema, "a", "token").await;
    let named = envelope(&schema, "b", "note").await;
    let left = (
        after,
        without_old_pii.stale().await.expect("counted"),
        named,
    );
    assert_eq!(left, (before, 2, ("notes".to_owned(), 2)), "left as it was");
    // With the key back, the values open as before and the next run moves them.
    let rotated = accounts(&schema, rotated());
    let report = rotated.reseal(&ResealOptions::new()).await;
    let moved = counted(&report.expect("resealed"));
    assert_eq!(
        (moved, rotated.stale().await.expect("counted")),
        ((6, 0, 0), 0)
    );
}

#[tokio::test]
async fn a_value_that_does_not_open_is_reported_and_left_as_it_is() {
    let schema = a_vault_of(&["a", "b", "c"]).await;
    // `a` holds no envelope, and `b` holds the envelope sealed for `c`.
    let another = stored(&schema, "c", "token").await;
    let pool = schema.pool();
    let plant = "UPDATE vault_accounts SET token = 'not an envelope' WHERE name = 'a'";
    pool.execute(plant).await.expect("planted");
    let moved = format!("UPDATE vault_accounts SET token = '{another}' WHERE name = 'b'");
    pool.execute(&moved).await.expect("planted");
    let rotated = accounts(&schema, rotated());

    let report = rotated.reseal(&ResealOptions::new()).await;
    let report = report.expect("a value that does not open does not stop the run");

    // Every other secret of the three rows is rewritten.
    let done = (counted(&report), report.refused(), report.not_held().len());
    assert_eq!(done, ((10, 0, 2), 2, 0), "{report:?}");
    let left = [
        stored(&schema, "a", "token").await,
        stored(&schema, "b", "token").await,
    ];
    assert_eq!(left, ["not an envelope".to_owned(), another]);
    assert_eq!(rotated.stale().await.expect("counted"), 2);
}

#[tokio::test]
async fn a_reseal_reaches_soft_deleted_rows_and_skips_an_absent_secret() {
    let schema = a_vault_of(&["a"]).await;
    let first = accounts(&schema, first_keys());
    let bare = Account {
        note: None,
        ..account("b")
    };
    first.insert(&bare).await.expect("stored");
    mark(&schema, "a", true).await;
    let rotated = accounts(&schema, rotated());
    assert_eq!(rotated.stale().await.expect("counted"), 2);

    let report = rotated.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    // Four secrets of the deleted row, three of the one with no note.
    assert_eq!(counted(&report), (7, 0, 0), "{report:?}");
    assert_eq!(rotated.stale().await.expect("counted"), 0);
    let retired = accounts(&schema, retired());
    let key = ("acme".to_owned(), "b".to_owned());
    let found = retired.find_by_key(&key).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&bare)));
    // The deleted row was resealed as it lay, and opens once it is restored.
    let key = ("acme".to_owned(), "a".to_owned());
    assert!(retired.find_by_key(&key).await.expect("read").is_none());
    mark(&schema, "a", false).await;
    let found = retired.find_by_key(&key).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&account("a"))));
}

#[tokio::test]
async fn a_reseal_needs_a_repository_that_holds_the_keys_the_columns_name() {
    let schema = a_vault_of(&["a"]).await;
    let options = ResealOptions::new();

    let keyless: SqlRepository<Account> = schema.pool().repository();
    let refused = keyless.stale().await.expect_err("no key manager");
    assert_eq!(refused.error_code(), "SQL_021");
    let refused = keyless.reseal(&options).await.expect_err("no key manager");
    assert_eq!(refused.error_code(), "SQL_021");

    let only_notes = KeyManager::builder().with_local_key("notes", &[2; 32]);
    let without_pii = accounts(&schema, only_notes);
    let refused = without_pii.reseal(&options).await.expect_err("no pii key");
    assert_eq!(refused.error_code(), "SQL_021");
    assert_eq!(envelope(&schema, "a", "token").await, ("pii".to_owned(), 1));
}
