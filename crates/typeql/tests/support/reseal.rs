//! The behaviour every TypeDB backend owes a reseal: the stored values of a model's encrypted
//! fields, moved to the keys the fields name today, as bodies that take a pool.
//!
//! Each body is handed a pool on an empty database of its own, with no key manager: a case
//! attaches the one it reads and writes with. A test binary supplies the pool and lists the
//! cases once, with [`reseal_cases`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use fundamental_core::Error as _;
use fundamental_core::model::typeql::Value;
use fundamental_core::secrets::SecretString;
use fundamental_db::{RepositoryReseal, ResealOptions, ResealReport};
use fundamental_encryption::{
    EncryptedBytes, EncryptionAlgorithm, KeyManager, KeyManagerBuilder, decode_envelope,
};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::migration::TypeqlSchema;
use fundamental_typeql::{
    Answer, Backend, BackendTransaction, BeginOptions, Concept, Query, TransactionKind,
    TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction,
};

/// An entity with a secret under a key of its own and an optional one under the default key.
#[derive(Entity, Clone)]
#[entity(plays(Treatment::patient))]
pub struct Patient {
    #[entity(id)]
    pub id: String,
    #[entity(encrypted = "pii")]
    pub diagnosis: SecretString,
    pub insurance: Option<SecretString>,
}

/// The patient as its model once was: its insurance under a key of its own, `legacy`.
#[derive(Entity, Clone)]
#[entity(name = "patient")]
pub struct FormerPatient {
    #[entity(id)]
    pub id: String,
    #[entity(encrypted = "pii")]
    pub diagnosis: SecretString,
    #[entity(encrypted = "legacy")]
    pub insurance: Option<SecretString>,
}

/// The patient with its insurance under `DEFAULT`: another key than `default`.
#[derive(Entity, Clone)]
#[entity(name = "patient")]
pub struct ShoutedPatient {
    #[entity(id)]
    pub id: String,
    #[entity(encrypted = "pii")]
    pub diagnosis: SecretString,
    #[entity(encrypted = "DEFAULT")]
    pub insurance: Option<SecretString>,
}

/// A subtype, with a secret of its own beside those it inherits.
#[derive(Entity, Clone)]
pub struct Inpatient {
    #[entity(sub)]
    pub patient: Patient,
    pub ward_note: Option<SecretString>,
}

#[derive(Entity, Clone)]
#[entity(plays(Treatment::doctor))]
pub struct Doctor {
    #[entity(id)]
    pub id: String,
}

/// A keyed relation with a secret.
#[derive(Relation, Clone)]
pub struct Treatment {
    #[relation(id)]
    pub id: String,
    #[relation(role(Patient))]
    pub patient: String,
    #[relation(role(Doctor))]
    pub doctor: String,
    pub notes: SecretString,
}

/// An entity that is deleted by marking it, with a secret.
#[derive(Entity, Clone)]
#[entity(soft_delete)]
pub struct Referral {
    #[entity(id)]
    pub id: String,
    #[entity(encrypted = "pii")]
    pub reason: SecretString,
}

pub(super) fn secret(text: &str) -> SecretString {
    SecretString::new(text.to_owned())
}

/// The patient keyed `id`, diagnosed with `flu-<id>` and insured under `ins-<id>`.
pub(super) fn patient(id: &str) -> Patient {
    Patient {
        id: id.to_owned(),
        diagnosis: secret(&format!("flu-{id}")),
        insurance: Some(secret(&format!("ins-{id}"))),
    }
}

/// The secrets of a patient, exposed: its key, the diagnosis and the insurance.
pub(super) fn exposed(patient: &Patient) -> (String, String, Option<String>) {
    (
        patient.id.clone(),
        patient.diagnosis.expose().clone(),
        patient.insurance.as_ref().map(|held| held.expose().clone()),
    )
}

/// The first version of the two keys the models name.
pub(super) fn first_keys() -> KeyManagerBuilder {
    KeyManager::builder()
        .with_local_key("pii", &[1; 32])
        .with_local_key("default", &[2; 32])
}

/// The second version of both keys, added to `keys`.
fn second_versions(keys: KeyManagerBuilder) -> KeyManagerBuilder {
    let algorithm = EncryptionAlgorithm::default();
    keys.with_key_version("pii", 2, &[3; 32], algorithm)
        .with_key_version("default", 2, &[4; 32], algorithm)
}

/// `pool`, sealing and opening with `keys`.
pub(super) fn with(pool: &TypeqlPool, keys: KeyManagerBuilder) -> TypeqlPool {
    pool.clone()
        .with_key_manager(Arc::new(keys.build().expect("a key manager")))
}

/// `pool`, holding both versions of both keys: what it holds while a key is rotated.
pub(super) fn rotated(pool: &TypeqlPool) -> TypeqlPool {
    with(pool, second_versions(first_keys()))
}

/// `pool`, holding the second version of both keys and not the first: what is left once the
/// old versions are retired.
fn retired(pool: &TypeqlPool) -> TypeqlPool {
    with(pool, second_versions(KeyManager::builder()))
}

/// Defines every model on `pool`, and answers it sealing with the first keys.
async fn clinic(pool: &TypeqlPool) -> TypeqlPool {
    pool.definition()
        .entity::<Patient>()
        .entity::<Inpatient>()
        .entity::<Doctor>()
        .entity::<Referral>()
        .relation::<Treatment>()
        .define()
        .await
        .expect("the schema is defined");
    with(pool, first_keys())
}

/// The clinic, with the patients keyed `ids` stored under the first keys.
async fn clinic_of(pool: &TypeqlPool, ids: &[&str]) -> TypeqlPool {
    let clinic = clinic(pool).await;
    let patients: Vec<Patient> = ids.iter().map(|id| patient(id)).collect();
    let stored = clinic.repository::<Patient>().insert_many(&patients).await;
    stored.expect("stored");
    clinic
}

/// What TypeDB holds under `attribute` for the patient keyed `id`.
pub(super) async fn stored(pool: &TypeqlPool, id: &str, attribute: &str) -> String {
    let text =
        format!("match $e isa patient, has patient-id == $id, has {attribute} $s; select $s;");
    let query = Query::new(text).bind("id", Value::String(id.to_owned()));
    let rows = pool
        .transaction(async |tx| tx.query(&query).await)
        .await
        .unwrap_or_else(|error: TypeqlError| panic!("the raw query failed: {error:?}"))
        .into_rows();
    let mut found: Vec<String> = rows
        .iter()
        .map(|row| match row.get("s") {
            Some(Concept::Attribute {
                value: Value::String(text),
                ..
            }) => text.clone(),
            other => panic!("`$s` is no string: {other:?}"),
        })
        .collect();
    assert_eq!(found.len(), 1, "one `{attribute}` for {id}: {found:?}");
    found.remove(0)
}

/// The key and the version the envelope under `attribute` names, for the patient keyed `id`.
async fn envelope(pool: &TypeqlPool, id: &str, attribute: &str) -> (String, u32) {
    let stored = stored(pool, id, attribute).await;
    let sealed: EncryptedBytes = decode_envelope(&stored).expect("an envelope");
    (sealed.key_id().to_owned(), sealed.key_version())
}

/// Replaces what the patient keyed `id` owns under `attribute` with `text`.
pub(super) async fn plant(pool: &TypeqlPool, id: &str, attribute: &str, text: &str) {
    let body = format!(
        "match $e isa patient, has patient-id == $id, has {attribute} $old; \
         delete has $old of $e; insert $e has {attribute} == $c;"
    );
    let query = Query::new(body)
        .bind("id", Value::String(id.to_owned()))
        .bind("c", Value::String(text.to_owned()));
    let planted: TypeqlResult<_> = pool.transaction(async |tx| tx.query(&query).await).await;
    planted.expect("planted");
}

/// What a report counted: the values rewritten, skipped and failed.
pub(super) fn counted(report: &ResealReport) -> (u64, u64, u64) {
    (report.rewritten(), report.skipped(), report.failed())
}

/// When, in a reseal's first write transaction, another writer commits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Meanwhile {
    /// After the batch was read and before its write transaction begins.
    BeforeTheWriteBegins,
    /// After the write transaction began, before its first query: the two overlap.
    DuringTheWrite,
}

/// A backend over the pool `inner` that lets one writer commit in the middle of a reseal:
/// `writer` updates `revised` once, at the moment `at` names.
pub(super) struct Racing {
    pub(super) inner: TypeqlPool,
    pub(super) race: Arc<Race>,
}

pub(super) struct Race {
    pub(super) writer: TypeqlPool,
    pub(super) revised: Patient,
    pub(super) at: Meanwhile,
    pub(super) ran: AtomicBool,
}

impl Race {
    /// Commits the other write, the first time `now` is its moment.
    async fn run_at(&self, now: Meanwhile, kind: TransactionKind) {
        if kind != TransactionKind::Write || now != self.at || self.ran.swap(true, Ordering::SeqCst)
        {
            return;
        }
        let patients = self.writer.repository::<Patient>();
        let updated = patients.update(&self.revised).await;
        updated.expect("the concurrent update commits");
    }
}

#[async_trait]
impl Backend for Racing {
    async fn begin(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        self.race
            .run_at(Meanwhile::BeforeTheWriteBegins, kind)
            .await;
        let tx = self.inner.begin_with_options(kind, options).await?;
        Ok(Box::new(RacingTransaction {
            tx,
            kind,
            race: Arc::clone(&self.race),
        }))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        self.inner.ping().await
    }

    async fn schema(&self) -> TypeqlResult<String> {
        self.inner.schema().await
    }
}

struct RacingTransaction {
    tx: TypeqlTransaction,
    kind: TransactionKind,
    race: Arc<Race>,
}

#[async_trait]
impl BackendTransaction for RacingTransaction {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        self.race.run_at(Meanwhile::DuringTheWrite, self.kind).await;
        self.tx.query(query).await
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        self.tx.commit().await
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        self.tx.rollback().await
    }

    async fn close(self: Box<Self>) -> TypeqlResult<()> {
        self.tx.rollback().await
    }
}

/// Reseals the patients `p1` and `p2` after a rotation, while another writer revises `p1`'s
/// diagnosis at the moment `at` names; then checks that the revision is what is stored.
async fn a_reseal_beside_a_write(pool: TypeqlPool, at: Meanwhile) {
    clinic_of(&pool, &["p1", "p2"]).await;
    let rotated = rotated(&pool);
    let revised = Patient {
        diagnosis: secret("revised"),
        ..patient("p1")
    };
    let race = Arc::new(Race {
        writer: rotated.clone(),
        revised: revised.clone(),
        at,
        ran: AtomicBool::new(false),
    });
    let racing = TypeqlPool::from_backend(Racing {
        inner: pool.clone(),
        race: Arc::clone(&race),
    });
    let racing = with(&racing, second_versions(first_keys()));

    let resealed = racing.repository::<Patient>();
    let report = resealed.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert!(race.ran.load(Ordering::SeqCst), "the other write ran");
    // `p1`'s diagnosis was changed first and is left to that write, which sealed `p1` anew;
    // `p2`'s two values are rewritten.
    assert_eq!(counted(&report), (2, 1, 0), "{report:?}");
    assert!(report.is_clean());
    let patients = retired(&pool).repository::<Patient>();
    let found = patients.find(&revised.id).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&revised)));
    let named = envelope(&rotated, "p1", "patient-diagnosis").await;
    assert_eq!(named, ("pii".to_owned(), 2));
    assert_eq!(patients.stale().await.expect("counted"), 0);
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! reseal_cases {
    ($with_pool:path) => {
        $crate::support::reseal::reseal_cases! {
            @each $with_pool;
            a_reseal_moves_every_value_to_the_current_version_and_the_old_one_is_retired,
            a_reseal_moves_a_value_to_the_key_its_field_names_now,
            a_key_id_that_differs_only_by_case_is_another_key,
            a_second_reseal_finds_nothing_and_writes_nothing,
            a_reseal_stopped_after_some_batches_goes_on_where_it_stopped,
            a_value_changed_before_its_rewrite_is_left_to_that_write,
            a_write_that_commits_during_a_rewrite_is_not_lost,
            a_value_under_a_key_that_is_not_held_is_reported_and_left_as_it_is,
            a_value_that_does_not_open_is_reported_and_left_as_it_is,
            a_reseal_reaches_subtypes_relations_and_the_soft_deleted,
            the_registry_reseals_every_sealed_model_once_and_no_other,
            a_reseal_needs_a_pool_that_holds_the_keys_the_fields_name,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::reseal::$case).await;
            }
        )*
    };
}
pub(crate) use reseal_cases;

pub async fn a_reseal_moves_every_value_to_the_current_version_and_the_old_one_is_retired(
    pool: TypeqlPool,
) {
    let clinic = clinic_of(&pool, &["p1", "p2", "p3"]).await;
    let current = clinic.repository::<Patient>().stale().await;
    assert_eq!(current.expect("counted"), 0, "nothing is stale before");
    let patients = rotated(&pool).repository::<Patient>();
    assert_eq!(patients.stale().await.expect("counted"), 3);

    let options = ResealOptions::new().with_batch_size(2);
    let report = patients.reseal(&options).await.expect("resealed");

    // Two fields of three patients, two values a batch: two batches a field.
    let done = (counted(&report), report.batches(), report.is_clean());
    assert_eq!(done, ((6, 0, 0), 4, true), "{report:?}");
    assert_eq!(patients.stale().await.expect("counted"), 0);
    let named = [
        envelope(&clinic, "p1", "patient-diagnosis").await,
        envelope(&clinic, "p3", "patient-insurance").await,
    ];
    assert_eq!(named, [("pii".to_owned(), 2), ("default".to_owned(), 2)]);

    let mut all = retired(&pool).repository::<Patient>().all().await;
    let all = all
        .as_mut()
        .expect("every value opens without the old versions");
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let expected = ["p1", "p2", "p3"].map(|id| exposed(&patient(id)));
    assert_eq!(all.iter().map(exposed).collect::<Vec<_>>(), expected);
}

pub async fn a_reseal_moves_a_value_to_the_key_its_field_names_now(pool: TypeqlPool) {
    clinic(&pool).await;
    let legacy = first_keys().with_local_key("legacy", &[5; 32]);
    let both = with(&pool, legacy);
    let former = FormerPatient {
        id: "p1".to_owned(),
        diagnosis: secret("flu-p1"),
        insurance: Some(secret("ins-p1")),
    };
    let stored = both.repository::<FormerPatient>().insert(&former).await;
    stored.expect("stored under the former key");
    let named = envelope(&both, "p1", "patient-insurance").await;
    assert_eq!(named, ("legacy".to_owned(), 1));
    let patients = both.repository::<Patient>();
    assert_eq!(patients.stale().await.expect("counted"), 1);

    let report = patients.reseal(&ResealOptions::new()).await;
    let report = report.expect("resealed");

    assert_eq!(counted(&report), (1, 0, 0), "{report:?}");
    let named = envelope(&both, "p1", "patient-insurance").await;
    assert_eq!(named, ("default".to_owned(), 1));
    // The former key is no longer held.
    let patients = with(&pool, first_keys()).repository::<Patient>();
    assert_eq!(patients.stale().await.expect("counted"), 0);
    let found = patients.find(&former.id).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&patient("p1"))));
}

pub async fn a_key_id_that_differs_only_by_case_is_another_key(pool: TypeqlPool) {
    clinic(&pool).await;
    let both = with(&pool, first_keys().with_local_key("DEFAULT", &[6; 32]));
    let shouted = ShoutedPatient {
        id: "p1".to_owned(),
        diagnosis: secret("flu-p1"),
        insurance: Some(secret("ins-p1")),
    };
    let stored = both.repository::<ShoutedPatient>().insert(&shouted).await;
    stored.expect("stored under the other key");
    let patients = both.repository::<Patient>();
    assert_eq!(patients.stale().await.expect("counted"), 1);

    let report = patients.reseal(&ResealOptions::new()).await;

    assert_eq!(counted(&report.expect("resealed")), (1, 0, 0));
    let named = envelope(&both, "p1", "patient-insurance").await;
    assert_eq!(named, ("default".to_owned(), 1));
    assert_eq!(patients.stale().await.expect("counted"), 0);
}

pub async fn a_second_reseal_finds_nothing_and_writes_nothing(pool: TypeqlPool) {
    clinic_of(&pool, &["p1", "p2"]).await;
    let rotated = rotated(&pool);
    let patients = rotated.repository::<Patient>();
    let options = ResealOptions::new();
    let first = RepositoryReseal::reseal(&patients, &options).await;
    assert_eq!(counted(&first.expect("resealed")), (4, 0, 0));
    let before = stored(&rotated, "p1", "patient-diagnosis").await;

    let again = RepositoryReseal::reseal(&patients, &options).await;
    let again = again.expect("resealed");

    assert_eq!(counted(&again), (0, 0, 0), "{again:?}");
    assert_eq!(again.batches(), 0);
    assert!(again.is_clean());
    let after = stored(&rotated, "p1", "patient-diagnosis").await;
    assert_eq!(before, after, "a current value is not sealed again");
    let stale = RepositoryReseal::stale(&patients).await;
    assert_eq!(stale.expect("counted"), 0);
}

pub async fn a_reseal_stopped_after_some_batches_goes_on_where_it_stopped(pool: TypeqlPool) {
    clinic_of(&pool, &["p1", "p2", "p3"]).await;
    let patients = rotated(&pool).repository::<Patient>();

    let stopped = ResealOptions::new().with_batch_size(1).with_max_batches(2);
    let first = patients.reseal(&stopped).await.expect("resealed");

    assert_eq!(counted(&first), (2, 0, 0), "{first:?}");
    assert_eq!(first.batches(), 2);
    assert!(!first.complete(), "stopped by its bound");
    assert_eq!(patients.stale().await.expect("counted"), 3);

    let rest = patients.reseal(&ResealOptions::new()).await;
    let rest = rest.expect("resealed");

    // The six values of the three patients, less the two the first run rewrote.
    assert_eq!(counted(&rest), (4, 0, 0), "{rest:?}");
    assert!(rest.is_clean());
    assert_eq!(patients.stale().await.expect("counted"), 0);
}

pub async fn a_value_changed_before_its_rewrite_is_left_to_that_write(pool: TypeqlPool) {
    a_reseal_beside_a_write(pool, Meanwhile::BeforeTheWriteBegins).await;
}

pub async fn a_write_that_commits_during_a_rewrite_is_not_lost(pool: TypeqlPool) {
    a_reseal_beside_a_write(pool, Meanwhile::DuringTheWrite).await;
}

pub async fn a_value_under_a_key_that_is_not_held_is_reported_and_left_as_it_is(pool: TypeqlPool) {
    let clinic = clinic_of(&pool, &["p1", "p2"]).await;
    let before = stored(&clinic, "p1", "patient-diagnosis").await;
    // The first version of `pii` is gone; both versions of `default` are held.
    let algorithm = EncryptionAlgorithm::default();
    let keys = KeyManager::builder()
        .with_key_version("pii", 2, &[3; 32], algorithm)
        .with_local_key("default", &[2; 32])
        .with_key_version("default", 2, &[4; 32], algorithm);
    let patients = with(&pool, keys).repository::<Patient>();
    assert_eq!(patients.stale().await.expect("counted"), 2);

    let report = patients.reseal(&ResealOptions::new()).await;
    let report = report.expect("a key that is not held does not stop the run");

    let done = (counted(&report), report.complete(), report.is_clean());
    assert_eq!(done, ((2, 0, 2), true, false), "{report:?}");
    let not_held: Vec<_> = report.not_held().iter().collect();
    assert_eq!(not_held, [(&("pii".to_owned(), 1), &2)]);
    let after = stored(&clinic, "p1", "patient-diagnosis").await;
    let named = envelope(&clinic, "p2", "patient-insurance").await;
    let left = (after, patients.stale().await.expect("counted"), named);
    assert_eq!(
        left,
        (before, 2, ("default".to_owned(), 2)),
        "left as it was"
    );
    // With the key back, the values open as before and the next run moves them.
    let patients = rotated(&pool).repository::<Patient>();
    let report = patients.reseal(&ResealOptions::new()).await;
    let moved = counted(&report.expect("resealed"));
    assert_eq!(
        (moved, patients.stale().await.expect("counted")),
        ((2, 0, 0), 0)
    );
}

pub async fn a_value_that_does_not_open_is_reported_and_left_as_it_is(pool: TypeqlPool) {
    let clinic = clinic_of(&pool, &["p1", "p2", "p3"]).await;
    // `p1` holds no envelope, and `p2` holds the envelope sealed for `p3`. The marker of an
    // encrypted field lets no plain text through, so `p1` holds the nearest thing to it.
    let truncated = r#"{"ciphertext":"aW5mbHVlbnph","key_id":"pii"}"#;
    plant(&clinic, "p1", "patient-diagnosis", truncated).await;
    let another = stored(&clinic, "p3", "patient-diagnosis").await;
    plant(&clinic, "p2", "patient-diagnosis", &another).await;
    let patients = rotated(&pool).repository::<Patient>();

    let report = patients.reseal(&ResealOptions::new()).await;
    let report = report.expect("a value that does not open does not stop the run");

    assert_eq!(counted(&report), (4, 0, 2), "{report:?}");
    assert_eq!(report.refused(), 2);
    assert!(report.not_held().is_empty());
    assert_eq!(stored(&clinic, "p1", "patient-diagnosis").await, truncated);
    assert_eq!(stored(&clinic, "p2", "patient-diagnosis").await, another);
    assert_eq!(patients.stale().await.expect("counted"), 2);
}

/// An inpatient, a treatment of it and a soft-deleted referral, stored in `clinic`.
async fn a_ward_in(clinic: &TypeqlPool) -> (Inpatient, Treatment, Referral) {
    let ward = Inpatient {
        patient: patient("p1"),
        ward_note: Some(secret("bed 4")),
    };
    let doctor = Doctor {
        id: "grace".to_owned(),
    };
    let treatment = Treatment {
        id: "t1".to_owned(),
        patient: "p1".to_owned(),
        doctor: "grace".to_owned(),
        notes: secret("rest"),
    };
    let referral = Referral {
        id: "r1".to_owned(),
        reason: secret("second opinion"),
    };
    let stored = clinic.repository::<Inpatient>().insert(&ward).await;
    stored.expect("stored");
    let stored = clinic.repository::<Doctor>().insert(&doctor).await;
    stored.expect("stored");
    let stored = clinic.relations::<Treatment>().insert(&treatment).await;
    stored.expect("stored");
    let referrals = clinic.repository::<Referral>();
    referrals.insert(&referral).await.expect("stored");
    assert!(referrals.soft_delete(&referral.id).await.expect("deleted"));
    (ward, treatment, referral)
}

pub async fn a_reseal_reaches_subtypes_relations_and_the_soft_deleted(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    let (ward, treatment, referral) = a_ward_in(&clinic).await;

    let rotated = rotated(&pool);
    let options = ResealOptions::new();
    let patients = rotated.repository::<Patient>();
    let inpatients = rotated.repository::<Inpatient>();
    let treatments = rotated.relations::<Treatment>();
    let referrals = rotated.repository::<Referral>();
    // A repository reads exactly its type: the inpatient is the subtype's to reseal.
    let stale = [
        patients.stale().await.expect("counted"),
        inpatients.stale().await.expect("counted"),
        treatments.stale().await.expect("counted"),
        referrals.stale().await.expect("counted"),
    ];
    assert_eq!(stale, [0, 1, 1, 1]);

    let of_patients = patients.reseal(&options).await.expect("resealed");
    let of_inpatients = inpatients.reseal(&options).await.expect("resealed");
    let of_treatments = treatments.reseal(&options).await.expect("resealed");
    let of_referrals = referrals.reseal(&options).await.expect("resealed");

    // The inpatient holds the two secrets it inherits, bound to the supertype's label, and
    // its own.
    let rewritten = [&of_patients, &of_inpatients, &of_treatments, &of_referrals];
    let rewritten = rewritten.map(ResealReport::rewritten);
    assert_eq!(rewritten, [0, 3, 1, 1], "{of_inpatients:?}");
    let clean = of_inpatients.is_clean() && of_treatments.is_clean() && of_referrals.is_clean();
    assert!(clean, "nothing was skipped or failed");

    every_secret_opens(&retired(&pool), &ward, &treatment, &referral).await;
}

pub async fn the_registry_reseals_every_sealed_model_once_and_no_other(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    let (ward, treatment, referral) = a_ward_in(&clinic).await;
    let schema = TypeqlSchema::new()
        .entity::<Patient>()
        .entity::<Inpatient>()
        .entity::<Doctor>()
        .entity::<Referral>()
        .relation::<Treatment>();
    // The doctor has no encrypted field; the inpatient is listed for those it inherits too.
    let listed: Vec<_> = schema
        .sealed_models()
        .iter()
        .map(|model| (model.label(), model.type_name()))
        .collect();
    let expected = [
        ("patient", "Patient"),
        ("inpatient", "Inpatient"),
        ("referral", "Referral"),
        ("treatment", "Treatment"),
    ];
    assert_eq!(listed, expected);

    let rotated = rotated(&pool);
    let mut stale = Vec::new();
    let mut rewritten = Vec::new();
    for model in schema.sealed_models() {
        stale.push(model.stale(&rotated).await.expect("counted"));
        let report = model.reseal(&rotated, &ResealOptions::new()).await;
        rewritten.push(report.expect("resealed").rewritten());
    }
    // As the repositories count them: each instance through the model of exactly its type.
    assert_eq!((stale, rewritten), (vec![0, 1, 1, 1], vec![0, 3, 1, 1]));

    every_secret_opens(&retired(&pool), &ward, &treatment, &referral).await;
}

/// Checks that `retired` opens the secrets of the inpatient, the treatment and the referral.
async fn every_secret_opens(
    retired: &TypeqlPool,
    ward: &Inpatient,
    treatment: &Treatment,
    referral: &Referral,
) {
    let found: Option<Inpatient> = retired
        .repository()
        .find(&ward.patient.id)
        .await
        .expect("read");
    let found = found.expect("stored");
    assert_eq!(exposed(&found.patient), exposed(&ward.patient));
    let note = found.ward_note.map(|note| note.expose_owned());
    assert_eq!(note, Some("bed 4".to_owned()));
    let found = retired.relations::<Treatment>().find(&treatment.id).await;
    let notes = found.expect("read").map(|found| found.notes.expose_owned());
    assert_eq!(notes, Some("rest".to_owned()));
    let found: Option<Referral> = retired
        .repository()
        .find_with_deleted(&referral.id)
        .await
        .expect("read");
    let reason = found.map(|found| found.reason.expose_owned());
    assert_eq!(reason, Some("second opinion".to_owned()));
}

pub async fn a_reseal_needs_a_pool_that_holds_the_keys_the_fields_name(pool: TypeqlPool) {
    let clinic = clinic_of(&pool, &["p1"]).await;
    let options = ResealOptions::new();
    let code = |refused: TypeqlError| refused.error_code();

    let keyless = pool.repository::<Patient>();
    assert_eq!(keyless.stale().await.map_err(code), Err("TYPEQL_031"));
    let refused = keyless.reseal(&options).await.map(|_| ());
    assert_eq!(refused.map_err(code), Err("TYPEQL_031"));

    let keys = KeyManager::builder().with_local_key("default", &[2; 32]);
    let without_pii = with(&pool, keys).repository::<Patient>();
    assert_eq!(without_pii.stale().await.map_err(code), Err("TYPEQL_032"));
    let refused = without_pii.reseal(&options).await.map(|_| ());
    assert_eq!(refused.map_err(code), Err("TYPEQL_032"));

    let in_a_transaction: TypeqlResult<_> = clinic
        .transaction(async |tx| {
            let patients = tx.repository::<Patient>();
            let stale = patients.stale().await?;
            let refused = patients.reseal(&options).await.map(|_| ());
            Ok((stale, refused.map_err(code)))
        })
        .await;
    assert_eq!(in_a_transaction.expect("read"), (0, Err("TYPEQL_045")));

    // A model with no encrypted field has nothing stale, and needs no key manager to say so.
    let doctors = pool.repository::<Doctor>();
    let stale = doctors.stale().await.expect("counted");
    let report = doctors.reseal(&options).await.expect("nothing to reseal");
    assert_eq!(
        (stale, counted(&report), report.is_clean()),
        (0, (0, 0, 0), true)
    );
}
