//! `stale` and `reseal` as a migrate binary runs them over YSQL: the models
//! `migrate_main!` lists, registered the way it registers them, counted and resealed through
//! their repositories on a real node (Docker).

#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::SqlDb;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::Repository;
use fundamental_db_migrator::{KeysArgs, ResealModels, ResealProbe, ResealThroughRepository as _};
use fundamental_encryption::{EncryptionAlgorithm, KeyManager, SharedKeyManager};
use fundamental_macros::Model;
use fundamental_sql::SqlPool;
use fundamental_test_containers::sql::SqlSchema;

#[derive(Clone, Debug, Model)]
#[model(sql, table = "vault_accounts")]
struct Account {
    #[model(id)]
    id: uuid::Uuid,
    owner: String,
    #[model(encrypted = "pii")]
    token: SecretString,
}

/// No `Secret` column: never a model of the keys commands.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "vault_wards")]
struct Ward {
    #[model(id)]
    id: uuid::Uuid,
    name: String,
}

/// The key `pii` at each of `versions`, the last one current.
fn keys(versions: &[u8]) -> SharedKeyManager {
    let algorithm = EncryptionAlgorithm::default();
    let mut builder = KeyManager::builder();
    for (at, version) in versions.iter().enumerate() {
        let material = [*version; 32];
        builder = if at == 0 && *version == 1 {
            builder.with_local_key("pii", &material)
        } else {
            builder.with_key_version("pii", u32::from(*version), &material, algorithm)
        };
    }
    Arc::new(builder.build().expect("a key manager"))
}

/// A schema with three accounts, sealed under version 1.
async fn a_vault() -> SqlSchema {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let table = "CREATE TABLE IF NOT EXISTS vault_accounts (id UUID NOT NULL, owner TEXT NOT NULL, \
                 token TEXT NOT NULL, PRIMARY KEY (id HASH))";
    let created = schema.pool().execute_ddl(table).await;
    created.expect("the table exists");
    let first = schema.pool().clone().with_key_manager(keys(&[1]));
    let accounts = first.repository::<Account>();
    for owner in ["ada", "grace", "edsger"] {
        let account = Account {
            id: uuid::Uuid::new_v4(),
            owner: owner.to_owned(),
            token: Secret::new(format!("tok-{owner}")),
        };
        accounts.insert(&account).await.expect("stored");
    }
    schema
}

/// The registry `migrate_main!` builds for `sql = (pool, [Account, Ward])`.
fn registry(models: ResealModels, pool: &SqlPool) -> ResealModels {
    let mut models = models;
    models.sql(pool);
    #[expect(
        clippy::needless_borrow,
        reason = "the reference is what lets method lookup pick the trait, as in `migrate_main!`"
    )]
    let () = {
        (&ResealProbe::<SqlDb, Account>::new()).register(&mut models);
        (&ResealProbe::<SqlDb, Ward>::new()).register(&mut models);
    };
    models
}

/// The lines a run says, and the code of the error it ends with.
async fn said(models: &ResealModels) -> (Vec<String>, Option<String>) {
    let mut lines = Vec::new();
    let mut say = |line: &str| lines.push(line.to_owned());
    let outcome = models.run(&mut say).await;
    let code = outcome.err().map(|error| error.error_code().to_owned());
    (lines, code)
}

fn lines(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|line| (*line).to_owned()).collect()
}

#[tokio::test]
async fn stale_counts_the_rows_of_each_listed_model_until_a_reseal_moves_them() {
    let schema = a_vault().await;
    let pool = schema.pool();
    let rotated = keys(&[1, 2]);

    let stale = registry(
        ResealModels::stale(KeysArgs::default(), rotated.clone()),
        pool,
    );
    let expected = [
        "sql vault_accounts (Account): 3 stale row(s)",
        "total: 3 stale in 1 of 1 model(s)",
    ];
    let found = (lines(&expected), Some("MIGRATE_KEYS_005".to_owned()));
    assert_eq!(said(&stale).await, found);

    let batches = KeysArgs::parse(&["--batch-size", "2"], true).expect("a flag of reseal");
    let reseal = registry(ResealModels::reseal(batches, rotated), pool);
    let expected = [
        "sql vault_accounts (Account): 3 rewritten, 0 skipped, 0 failed",
        "total: 3 rewritten, 0 skipped, 0 failed in 1 model(s), 0 not clean",
    ];
    assert_eq!(said(&reseal).await, (lines(&expected), None));

    // Version 1 is retired: no row needs it, and every row still opens.
    let retired = registry(ResealModels::stale(KeysArgs::default(), keys(&[2])), pool);
    let expected = [
        "sql vault_accounts (Account): 0 stale row(s)",
        "total: 0 stale in 0 of 1 model(s)",
    ];
    assert_eq!(said(&retired).await, (lines(&expected), None));
    let second = pool.clone().with_key_manager(keys(&[2]));
    let read = second.repository::<Account>().find_all(10, 0).await;
    let mut tokens: Vec<String> = read
        .expect("every row opens")
        .iter()
        .map(|account| account.token.expose().clone())
        .collect();
    tokens.sort();
    assert_eq!(tokens, ["tok-ada", "tok-edsger", "tok-grace"]);
}

#[tokio::test]
async fn a_key_that_is_not_held_is_named_on_the_tables_line_and_the_run_is_not_clean() {
    let schema = a_vault().await;
    let reseal = ResealModels::reseal(KeysArgs::default(), keys(&[2]));
    let reseal = registry(reseal, schema.pool());
    let expected = [
        "sql vault_accounts (Account): 0 rewritten, 0 skipped, 3 failed; not held: pii v1 (3)",
        "total: 0 rewritten, 0 skipped, 3 failed in 1 model(s), 1 not clean",
    ];
    let found = (lines(&expected), Some("MIGRATE_KEYS_006".to_owned()));
    assert_eq!(said(&reseal).await, found);
}
