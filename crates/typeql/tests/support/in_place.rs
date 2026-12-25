//! The behaviour every TypeDB backend owes a field that is converted where it is stored: a
//! model in transition reads plain text and ciphertext alike, and the run that converts the
//! rest is safe beside other writes, as bodies that take a pool.
//!
//! Each body is handed a pool on an empty database of its own, with no key manager. The
//! models are the patient of [`reseal`](super::reseal) at the stages of a conversion, so its
//! writers stand for the code of another deploy. A test binary lists the cases once, with
//! [`in_place_cases`]; the whole sequence, with its migrations, is among the migration cases.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fundamental_core::Error as _;
use fundamental_core::model::typeql::SealedField;
use fundamental_core::secrets::SecretString;
use fundamental_db::ResealOptions;
use fundamental_encryption::KeyManager;
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlResult};

use super::reseal::{
    Meanwhile, Patient, Race, Racing, counted, exposed, first_keys, patient, plant, rotated,
    secret, stored, with,
};

/// The patient as the first deploy declared it: its diagnosis a plain `String`.
#[derive(Entity, Clone)]
#[entity(name = "patient")]
pub struct PlainPatient {
    #[entity(id)]
    pub id: String,
    pub diagnosis: String,
    pub insurance: Option<SecretString>,
}

/// The patient while its diagnosis is encrypted in place.
#[derive(Entity, Clone)]
#[entity(name = "patient")]
pub struct SealingPatient {
    #[entity(id)]
    pub id: String,
    #[entity(encrypted = "pii", sealing)]
    pub diagnosis: SecretString,
    pub insurance: Option<SecretString>,
}

/// The patient while its diagnosis is decrypted in place.
#[derive(Entity, Clone)]
#[entity(name = "patient")]
pub struct UnsealingPatient {
    #[entity(id)]
    pub id: String,
    #[entity(unsealing)]
    pub diagnosis: String,
    pub insurance: Option<SecretString>,
}

/// The patient keyed `id` as the first deploy wrote it, diagnosed with `flu-<id>`.
fn plain(id: &str) -> PlainPatient {
    PlainPatient {
        id: id.to_owned(),
        diagnosis: format!("flu-{id}"),
        insurance: None,
    }
}

/// The patient keyed `id` as the model in transition writes it, diagnosed with `flu-<id>`.
fn sealing(id: &str) -> SealingPatient {
    SealingPatient {
        id: id.to_owned(),
        diagnosis: secret(&format!("flu-{id}")),
        insurance: None,
    }
}

fn key(id: &str) -> String {
    id.to_owned()
}

/// Defines the patient in transition on `pool`, whose attribute type takes plain text and
/// ciphertext alike, and answers the pool sealing with the keys.
async fn in_transition(pool: &TypeqlPool) -> TypeqlPool {
    pool.definition()
        .entity::<SealingPatient>()
        .define()
        .await
        .expect("the schema is defined");
    with(pool, first_keys())
}

/// The error code of what `refused` is.
fn code<T>(refused: TypeqlResult<T>) -> Result<(), &'static str> {
    refused.map(|_| ()).map_err(|refused| refused.error_code())
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! in_place_cases {
    ($with_pool:path) => {
        $crate::support::in_place::in_place_cases! {
            @each $with_pool;
            a_value_changed_before_it_is_sealed_is_left_to_that_write,
            a_write_that_commits_while_stored_values_are_sealed_is_not_lost,
            a_pool_with_no_key_manager_reads_what_is_plain_and_refuses_the_rest,
            converting_stored_values_needs_a_pool_and_the_key_a_field_is_sealed_under,
            an_envelope_that_does_not_open_is_reported_and_left_when_stored_values_are_opened,
            plain_text_that_starts_as_an_envelope_is_taken_for_one,
            a_reseal_leaves_a_field_in_transition_alone,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::in_place::$case).await;
            }
        )*
    };
}
pub(crate) use in_place_cases;

/// Seals the plain diagnoses of `p1` and `p2` while another writer, running the code that
/// already seals, revises `p1` at the moment `at` names; then checks that the revision is
/// what is stored.
async fn a_seal_beside_a_write(pool: TypeqlPool, at: Meanwhile) {
    let clinic = in_transition(&pool).await;
    let old_code = clinic.repository::<PlainPatient>();
    let written = old_code.insert_many(&[plain("p1"), plain("p2")]).await;
    written.expect("stored as plain text");
    let revised = Patient {
        diagnosis: secret("revised"),
        ..patient("p1")
    };
    let race = Arc::new(Race {
        writer: clinic.clone(),
        revised: revised.clone(),
        at,
        ran: AtomicBool::new(false),
    });
    let racing = TypeqlPool::from_backend(Racing {
        inner: pool.clone(),
        race: Arc::clone(&race),
    });
    let racing = with(&racing, first_keys());

    let report = racing
        .repository::<SealingPatient>()
        .seal_stored(&ResealOptions::new())
        .await;
    let report = report.expect("sealed");

    assert!(race.ran.load(Ordering::SeqCst), "the other write ran");
    // `p1` was changed first and is left to that write, which sealed it; `p2` is sealed.
    assert_eq!(counted(&report), (1, 1, 0), "{report:?}");
    assert!(report.is_clean());
    let patients = clinic.repository::<Patient>();
    let found = patients.find(&revised.id).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&revised)));
    let found = patients
        .find(&key("p2"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis.expose(), "flu-p2");
    let left = clinic.repository::<SealingPatient>().stored_plain().await;
    assert_eq!(left.expect("counted"), 0);
}

pub async fn a_value_changed_before_it_is_sealed_is_left_to_that_write(pool: TypeqlPool) {
    a_seal_beside_a_write(pool, Meanwhile::BeforeTheWriteBegins).await;
}

pub async fn a_write_that_commits_while_stored_values_are_sealed_is_not_lost(pool: TypeqlPool) {
    a_seal_beside_a_write(pool, Meanwhile::DuringTheWrite).await;
}

/// The clinic in transition, holding `p1` as plain text and `p2` as ciphertext.
async fn one_of_each(pool: &TypeqlPool) -> TypeqlPool {
    let clinic = in_transition(pool).await;
    let old_code = clinic.repository::<PlainPatient>();
    old_code.insert(&plain("p1")).await.expect("plain text");
    let new_code = clinic.repository::<SealingPatient>();
    new_code.insert(&sealing("p2")).await.expect("ciphertext");
    clinic
}

pub async fn a_pool_with_no_key_manager_reads_what_is_plain_and_refuses_the_rest(pool: TypeqlPool) {
    one_of_each(&pool).await;

    // Being encrypted: a plain value is read, an envelope is not, and nothing is written.
    let keyless = pool.repository::<SealingPatient>();
    let found = keyless.find(&key("p1")).await;
    let found = found.expect("plain text needs no key").expect("stored");
    assert_eq!(found.diagnosis.expose(), "flu-p1");
    assert_eq!(code(keyless.find(&key("p2")).await), Err("TYPEQL_031"));
    let written = code(keyless.insert(&sealing("p3")).await);
    assert_eq!(written, Err("TYPEQL_031"));
    assert_eq!(keyless.stored_plain().await.expect("counted"), 1);

    a_keyless_pool_reads_and_writes_the_plain_values_of_a_field_being_decrypted(&pool).await;
}

/// Being decrypted: the same reads, and a write, which is plain text, needs no key.
async fn a_keyless_pool_reads_and_writes_the_plain_values_of_a_field_being_decrypted(
    pool: &TypeqlPool,
) {
    let keyless = pool.repository::<UnsealingPatient>();
    let found = keyless.find(&key("p1")).await;
    let mut found = found.expect("plain text needs no key").expect("stored");
    assert_eq!(found.diagnosis, "flu-p1");
    assert_eq!(code(keyless.find(&key("p2")).await), Err("TYPEQL_031"));
    found.diagnosis = "revised".to_owned();
    let written = keyless.update(&found).await;
    written.expect("plain text is written without a key");
    assert_eq!(stored(pool, "p1", "patient-diagnosis").await, "revised");
    assert_eq!(keyless.stored_sealed().await.expect("counted"), 1);
}

pub async fn converting_stored_values_needs_a_pool_and_the_key_a_field_is_sealed_under(
    pool: TypeqlPool,
) {
    let clinic = in_transition(&pool).await;
    let old_code = clinic.repository::<PlainPatient>();
    old_code.insert(&plain("p1")).await.expect("plain text");
    let options = ResealOptions::new();

    let keyless = pool.repository::<SealingPatient>();
    assert_eq!(code(keyless.seal_stored(&options).await), Err("TYPEQL_031"));
    let keyless = pool.repository::<UnsealingPatient>();
    assert_eq!(code(keyless.open_stored(&options).await), Err("TYPEQL_031"));

    let keys = KeyManager::builder().with_local_key("default", &[2; 32]);
    let without_pii = with(&pool, keys);
    let sealing = without_pii.repository::<SealingPatient>();
    assert_eq!(code(sealing.seal_stored(&options).await), Err("TYPEQL_032"));
    // Opening asks for no one key: each envelope names its own, and none is stored.
    let unsealing = without_pii.repository::<UnsealingPatient>();
    let report = unsealing.open_stored(&options).await;
    let report = report.expect("nothing to open");
    assert_eq!((counted(&report), report.is_clean()), ((0, 0, 0), true));

    a_transaction_counts_and_does_not_convert(&clinic).await;
    assert_eq!(stored(&pool, "p1", "patient-diagnosis").await, "flu-p1");
    a_model_with_no_field_in_transition_has_nothing_to_convert(&pool).await;
}

/// A run commits batch by batch, so a transaction's repository refuses it; it still counts.
async fn a_transaction_counts_and_does_not_convert(clinic: &TypeqlPool) {
    let options = ResealOptions::new();
    let in_a_transaction: TypeqlResult<_> = clinic
        .transaction(async |tx| {
            let patients = tx.repository::<SealingPatient>();
            let plain = patients.stored_plain().await?;
            let sealed = code(patients.seal_stored(&options).await);
            let patients = tx.repository::<UnsealingPatient>();
            let opened = code(patients.open_stored(&options).await);
            Ok((plain, sealed, opened))
        })
        .await;
    assert_eq!(
        in_a_transaction.expect("read"),
        (1, Err("TYPEQL_050"), Err("TYPEQL_050"))
    );
}

/// Nothing to convert, and no key needed to say so.
async fn a_model_with_no_field_in_transition_has_nothing_to_convert(pool: &TypeqlPool) {
    let patients = pool.repository::<Patient>();
    let report = patients.seal_stored(&ResealOptions::new()).await;
    let report = report.expect("nothing to seal");
    assert_eq!((counted(&report), report.is_clean()), ((0, 0, 0), true));
    assert_eq!(patients.stored_sealed().await.expect("counted"), 0);
}

/// The clinic in transition with three sealed patients, `p2` holding the envelope that was
/// sealed for `p3`, and that envelope.
async fn one_envelope_moved(pool: &TypeqlPool) -> (TypeqlPool, String) {
    let clinic = in_transition(pool).await;
    let patients = ["p1", "p2", "p3"].map(sealing);
    let new_code = clinic.repository::<SealingPatient>();
    new_code.insert_many(&patients).await.expect("ciphertext");
    let another = stored(&clinic, "p3", "patient-diagnosis").await;
    plant(&clinic, "p2", "patient-diagnosis", &another).await;
    (clinic, another)
}

pub async fn an_envelope_that_does_not_open_is_reported_and_left_when_stored_values_are_opened(
    pool: TypeqlPool,
) {
    let (clinic, another) = one_envelope_moved(&pool).await;
    let options = ResealOptions::new();

    // The key the envelopes name is not held: none is opened, and each is named.
    let keys = KeyManager::builder().with_local_key("default", &[2; 32]);
    let without_pii = with(&pool, keys).repository::<UnsealingPatient>();
    let report = without_pii.open_stored(&options).await;
    let report = report.expect("a key that is not held does not stop the run");
    let done = (counted(&report), report.complete(), report.is_clean());
    assert_eq!(done, ((0, 0, 3), true, false), "{report:?}");
    let not_held: Vec<_> = report.not_held().iter().collect();
    assert_eq!(not_held, [(&("pii".to_owned(), 1), &3)]);

    // With the key, the two that are their instance's own are opened.
    let patients = clinic.repository::<UnsealingPatient>();
    let report = patients.open_stored(&options).await.expect("opened");
    assert_eq!((counted(&report), report.refused()), ((2, 0, 1), 1));
    assert_eq!(stored(&clinic, "p1", "patient-diagnosis").await, "flu-p1");
    assert_eq!(stored(&clinic, "p2", "patient-diagnosis").await, another);
    assert_eq!(patients.stored_sealed().await.expect("counted"), 1);
}

pub async fn a_reseal_leaves_a_field_in_transition_alone(pool: TypeqlPool) {
    let clinic = in_transition(&pool).await;
    let written = clinic
        .repository::<PlainPatient>()
        .insert(&plain("p1"))
        .await;
    written.expect("stored as plain text");
    let insured = SealingPatient {
        insurance: Some(secret("ins-p2")),
        ..sealing("p2")
    };
    let patients = clinic.repository::<SealingPatient>();
    patients
        .insert(&insured)
        .await
        .expect("stored as ciphertext");
    let before = stored(&clinic, "p2", "patient-diagnosis").await;

    // A second version of both keys: the insurance, an encrypted field, is stale; the
    // diagnosis, plain in `p1` and sealed in `p2`, is the transition's to finish.
    let patients = rotated(&pool).repository::<SealingPatient>();
    assert_eq!(patients.stale().await.expect("counted"), 1);
    let report = patients
        .reseal(&ResealOptions::new())
        .await
        .expect("resealed");
    assert_eq!((counted(&report), report.is_clean()), ((1, 0, 0), true));
    let after = stored(&clinic, "p2", "patient-diagnosis").await;
    let plain = stored(&clinic, "p1", "patient-diagnosis").await;
    assert_eq!((plain.as_str(), after), ("flu-p1", before));
    assert_eq!(patients.stored_plain().await.expect("counted"), 1);
}

pub async fn plain_text_that_starts_as_an_envelope_is_taken_for_one(pool: TypeqlPool) {
    let clinic = in_transition(&pool).await;
    let lookalike = r#"{"ciphertext":"QUJD","key_id":"pii"} is what the log said"#;
    let written = PlainPatient {
        diagnosis: lookalike.to_owned(),
        ..plain("p1")
    };
    let stored_one = clinic.repository::<PlainPatient>().insert(&written).await;
    stored_one.expect("stored as plain text");
    assert!(SealedField::is_envelope(lookalike));

    // The server, the run and the model tell an envelope the same way: none takes it for
    // plain text, and the read says so instead of handing it out as the secret.
    let patients = clinic.repository::<SealingPatient>();
    assert_eq!(patients.stored_plain().await.expect("counted"), 0);
    let report = patients.seal_stored(&ResealOptions::new()).await;
    assert_eq!(counted(&report.expect("nothing to seal")), (0, 0, 0));
    let refused: Result<_, TypeqlError> = patients.find(&key("p1")).await;
    assert_eq!(code(refused), Err("TYPEQL_032"));
    assert_eq!(stored(&clinic, "p1", "patient-diagnosis").await, lookalike);

    // Written again through the model in transition, it is sealed like any other value.
    let rewritten = SealingPatient {
        diagnosis: secret(lookalike),
        ..sealing("p1")
    };
    patients.update(&rewritten).await.expect("sealed");
    let found = patients
        .find(&key("p1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis.expose(), lookalike);
}
