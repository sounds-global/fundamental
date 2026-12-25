//! `stale` and `reseal` as a migrate binary runs them: the registry `migrate_main!` builds from
//! the TypeDB schema, the lines it says, and the exit status [`run_main`] turns its verdict
//! into, against TypeDB's engine run inside this process.

use std::process::ExitCode;
use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::SqlDb;
use fundamental_core::secrets::SecretString;
use fundamental_db::migration::MigrationResult;
use fundamental_db_migrator::{
    KeysArgs, MigrateCommand, ResealModels, ResealProbe, ResealThroughRepository as _,
    ResealUnreadable as _, run_main,
};
use fundamental_encryption::{EncryptionAlgorithm, KeyManager, SharedKeyManager};
use fundamental_macros::{Entity, Model};
use fundamental_typeql::TypeqlPool;
use fundamental_typeql::migration::TypeqlSchema;
use fundamental_typeql_memory::MemoryTypedb;
use tokio::runtime::Handle;
use tokio::task::block_in_place;

#[derive(Entity, Clone)]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii")]
    diagnosis: SecretString,
}

/// A subtype: it holds the diagnosis it inherits and a note of its own.
#[derive(Entity, Clone)]
struct Inpatient {
    #[entity(sub)]
    patient: Patient,
    #[entity(encrypted = "pii")]
    ward_note: SecretString,
}

/// No encrypted field: never a model of the keys commands.
#[derive(Entity, Clone)]
struct Ward {
    #[entity(id)]
    id: String,
}

/// What the app's migrate binary and its migrations test share.
fn schema() -> TypeqlSchema {
    TypeqlSchema::new()
        .entity::<Ward>()
        .entity::<Patient>()
        .entity::<Inpatient>()
}

fn secret(text: &str) -> SecretString {
    SecretString::new(text.to_owned())
}

fn patient(id: &str) -> Patient {
    Patient {
        id: id.to_owned(),
        diagnosis: secret("flu"),
    }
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

/// A database holding two patients and an inpatient, sealed under version 1.
async fn clinic() -> (MemoryTypedb, TypeqlPool) {
    let database = MemoryTypedb::new().expect("a memory database");
    let pool = database.pool();
    let defined = pool
        .definition()
        .entity::<Ward>()
        .entity::<Patient>()
        .entity::<Inpatient>()
        .define()
        .await;
    defined.expect("the schema is defined");
    let first = pool.clone().with_key_manager(keys(&[1]));
    let patients = [patient("p1"), patient("p2")];
    let stored = first.repository::<Patient>().insert_many(&patients).await;
    stored.expect("stored");
    let inpatient = Inpatient {
        patient: patient("p3"),
        ward_note: secret("bed 4"),
    };
    let stored = first.repository::<Inpatient>().insert(&inpatient).await;
    stored.expect("stored");
    (database, pool)
}

fn args(flags: &[&str], batched: bool) -> KeysArgs {
    KeysArgs::parse(flags, batched).expect("flags of the command")
}

/// The registry `migrate_main!` builds for `typeql = (pool, schema)`.
fn registry(models: ResealModels, pool: &TypeqlPool) -> ResealModels {
    let mut models = models;
    models.typeql(pool, &schema());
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

#[tokio::test(flavor = "multi_thread")]
async fn stale_counts_each_sealed_model_until_a_reseal_moves_every_value() {
    let (_database, pool) = clinic().await;
    let rotated = keys(&[1, 2]);

    let stale = registry(
        ResealModels::stale(KeysArgs::default(), rotated.clone()),
        &pool,
    );
    let before = said(&stale).await;
    let expected = [
        "typeql patient (Patient): 2 stale instance(s)",
        "typeql inpatient (Inpatient): 1 stale instance(s)",
        "total: 3 stale in 2 of 2 model(s)",
    ];
    assert_eq!(
        before,
        (lines(&expected), Some("MIGRATE_KEYS_005".to_owned()))
    );

    // The inpatient's two values, the inherited one among them, are rewritten once: through it.
    let reseal = registry(ResealModels::reseal(KeysArgs::default(), rotated), &pool);
    let expected = [
        "typeql patient (Patient): 2 rewritten, 0 skipped, 0 failed",
        "typeql inpatient (Inpatient): 2 rewritten, 0 skipped, 0 failed",
        "total: 4 rewritten, 0 skipped, 0 failed in 2 model(s), 0 not clean",
    ];
    assert_eq!(said(&reseal).await, (lines(&expected), None));

    // Version 1 is retired: nothing needs it any more.
    let retired = registry(ResealModels::stale(KeysArgs::default(), keys(&[2])), &pool);
    let expected = [
        "typeql patient (Patient): 0 stale instance(s)",
        "typeql inpatient (Inpatient): 0 stale instance(s)",
        "total: 0 stale in 0 of 2 model(s)",
    ];
    assert_eq!(said(&retired).await, (lines(&expected), None));
}

fn lines(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|line| (*line).to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_is_not_held_is_named_on_its_models_line_and_the_run_is_not_clean() {
    let (_database, pool) = clinic().await;
    let reseal = registry(ResealModels::reseal(KeysArgs::default(), keys(&[2])), &pool);
    let expected = [
        "typeql patient (Patient): 0 rewritten, 0 skipped, 2 failed; not held: pii v1 (2)",
        "typeql inpatient (Inpatient): 0 rewritten, 0 skipped, 2 failed; not held: pii v1 (2)",
        "total: 0 rewritten, 0 skipped, 4 failed in 2 model(s), 2 not clean",
    ];
    assert_eq!(
        said(&reseal).await,
        (lines(&expected), Some("MIGRATE_KEYS_006".to_owned()))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reseal_cut_short_says_so_and_is_not_clean() {
    let (_database, pool) = clinic().await;
    let flags = [
        "--model",
        "Patient",
        "--batch-size",
        "1",
        "--max-batches",
        "1",
    ];
    let reseal = registry(
        ResealModels::reseal(args(&flags, true), keys(&[1, 2])),
        &pool,
    );
    let expected = [
        "typeql patient (Patient): 1 rewritten, 0 skipped, 0 failed; stopped by --max-batches",
        "total: 1 rewritten, 0 skipped, 0 failed in 1 model(s), 1 not clean",
    ];
    assert_eq!(
        said(&reseal).await,
        (lines(&expected), Some("MIGRATE_KEYS_006".to_owned()))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_is_chosen_by_its_label_or_its_type_and_an_unknown_name_is_refused() {
    let (_database, pool) = clinic().await;
    let rotated = keys(&[1, 2]);
    let one = |flags: &[&str]| {
        registry(
            ResealModels::stale(args(flags, false), rotated.clone()),
            &pool,
        )
    };

    let (by_label, _) = said(&one(&["--model", "inpatient"])).await;
    let (by_type, _) = said(&one(&["--model", "Inpatient"])).await;
    let expected = [
        "typeql inpatient (Inpatient): 1 stale instance(s)",
        "total: 1 stale in 1 of 1 model(s)",
    ];
    assert_eq!((by_label, by_type), (lines(&expected), lines(&expected)));

    // A model with no encrypted field is not one of these, and nothing is read for a typo.
    let unknown = said(&one(&["--model", "Ward", "--model", "Patient"])).await;
    assert_eq!(unknown, (Vec::new(), Some("MIGRATE_KEYS_003".to_owned())));
    let absent = said(&one(&["--engine", "sql"])).await;
    assert_eq!(absent, (Vec::new(), Some("MIGRATE_KEYS_004".to_owned())));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schema_with_no_encrypted_field_has_nothing_to_reseal_and_is_clean() {
    let database = MemoryTypedb::new().expect("a memory database");
    let mut models = ResealModels::reseal(KeysArgs::default(), keys(&[1]));
    models.typeql(&database.pool(), &TypeqlSchema::new().entity::<Ward>());
    let expected = ["no model holds an encrypted field: nothing to reseal"];
    assert_eq!(said(&models).await, (lines(&expected), None));
}

/// A YSQL model with a repository and a `Secret` column.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "accounts")]
struct Account {
    #[model(id)]
    id: uuid::Uuid,
    #[model(encrypted = "pii")]
    token: SecretString,
}

/// One declared without its row conversion: no repository reads it, and it has a secret.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "ledgers", no_from_row)]
#[expect(dead_code, reason = "only what the derive says of it is read")]
struct Ledger {
    #[model(id)]
    id: uuid::Uuid,
    #[model(encrypted = "pii")]
    memo: SecretString,
}

/// One declared without its row conversion that has no secret.
#[derive(Clone, Debug, Model)]
#[model(sql, table = "counters", no_from_row)]
#[expect(dead_code, reason = "only what the derive says of it is read")]
struct Counter {
    #[model(id)]
    id: uuid::Uuid,
    count: i64,
}

#[tokio::test]
async fn a_listed_model_no_repository_reads_is_reported_and_never_clean() {
    let mut models = ResealModels::stale(KeysArgs::default(), keys(&[1]));
    // As `migrate_main!` registers `sql = (<conn>, [Account, Ledger, Counter])`. No pool is
    // given here, so the account, which has a repository, is left out.
    #[expect(
        clippy::needless_borrow,
        reason = "the reference is what lets method lookup pick the trait, as in `migrate_main!`"
    )]
    let () = {
        (&ResealProbe::<SqlDb, Account>::new()).register(&mut models);
        (&ResealProbe::<SqlDb, Ledger>::new()).register(&mut models);
        (&ResealProbe::<SqlDb, Counter>::new()).register(&mut models);
    };

    let (answered, code) = said(&models).await;
    let [ledger, total] = answered.as_slice() else {
        panic!("one model and the total: {answered:?}");
    };
    assert!(
        ledger.starts_with("sql ledgers (Ledger): cannot be resealed: "),
        "{ledger}"
    );
    assert_eq!(total, "total: 0 stale in 1 of 1 model(s)");
    assert_eq!(code.as_deref(), Some("MIGRATE_KEYS_005"));
}

/// One subcommand of the binary, as `migrate_main!` runs it: `run_main` parses the words, and
/// the closure builds the registry and runs it on the runtime.
fn binary(words: &[&str], pool: &TypeqlPool, keys: &SharedKeyManager) -> ExitCode {
    run_main(words, |command| {
        block_in_place(|| Handle::current().block_on(ran(command, pool, keys)))
    })
}

/// The arms `migrate_main!` writes for `stale` and `reseal`.
async fn ran(
    command: MigrateCommand,
    pool: &TypeqlPool,
    keys: &SharedKeyManager,
) -> MigrationResult<()> {
    let models = match command {
        MigrateCommand::Stale(args) => ResealModels::stale(args, keys.clone()),
        MigrateCommand::Reseal(args) => ResealModels::reseal(args, keys.clone()),
        other => panic!("not a keys command: {other:?}"),
    };
    registry(models, pool).run(&mut |_| {}).await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_binary_exits_three_while_a_key_cannot_be_retired_and_zero_once_it_can() {
    let (_database, pool) = clinic().await;
    let rotated = keys(&[1, 2]);
    let exits = [
        binary(&["stale"], &pool, &rotated),
        binary(&["reseal", "--batch-size", "2"], &pool, &rotated),
        binary(&["stale"], &pool, &rotated),
        // A flag the command does not take is a usage error, and one that names nothing a failure.
        binary(&["stale", "--batch-size", "2"], &pool, &rotated),
        binary(&["stale", "--model", "nobody"], &pool, &rotated),
    ];
    let expected = [
        ExitCode::from(3),
        ExitCode::SUCCESS,
        ExitCode::SUCCESS,
        ExitCode::from(2),
        ExitCode::FAILURE,
    ];
    assert_eq!(exits, expected);
}
