//! The behaviour every TypeDB backend owes a model with encrypted fields, as bodies that take
//! a pool.
//!
//! Each body is handed a pool on an empty database of its own, with no key manager: a case
//! attaches the one it reads and writes with. A test binary supplies the pool and lists the
//! cases once, with [`encryption_cases`].

use std::collections::HashMap;
use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::TypeqlEntity;
use fundamental_core::model::typeql::{AttributeType, SealRefusal, SealedField, Value};
use fundamental_core::secrets::{SecretBytes, SecretString};
use fundamental_db::{
    KeyedRepositoryTransaction, RepositoryTransaction, Transaction, Transactional,
};
use fundamental_encryption::{
    EncryptedBytes, EncryptionAlgorithm, KeyManager, KeyManagerBuilder, SharedKeyManager,
    decode_envelope,
};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::migration::{TypeqlMigrationError, TypeqlSchema};
use fundamental_typeql::{
    Concept, Query, Snapshot, TypeqlConnections, TypeqlError, TypeqlPool, TypeqlResult, TypeqlRow,
    typeql,
};
use uuid::Uuid;

/// An entity with a secret under a key of its own, an optional one and optional bytes.
#[derive(Entity, Clone)]
#[entity(plays(Treatment::patient))]
pub struct Patient {
    #[entity(id)]
    pub id: Uuid,
    pub name: String,
    #[entity(encrypted = "pii")]
    pub diagnosis: SecretString,
    pub insurance: Option<SecretString>,
    pub scan: Option<SecretBytes>,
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
    pub id: Uuid,
    #[relation(role(Patient))]
    pub patient: Uuid,
    #[relation(role(Doctor))]
    pub doctor: String,
    pub notes: SecretString,
}

fn secret(text: &str) -> SecretString {
    SecretString::new(text.to_owned())
}

/// A patient called `name`, diagnosed with `diagnosis` and insured under `<name>-INS`.
fn patient(name: &str, diagnosis: &str) -> Patient {
    Patient {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        diagnosis: secret(diagnosis),
        insurance: Some(secret(&format!("{name}-INS"))),
        scan: None,
    }
}

/// The secrets of a patient, exposed: the diagnosis, the insurance and the scan.
type Exposed = (String, Option<String>, Option<Vec<u8>>);

fn exposed(patient: &Patient) -> Exposed {
    (
        patient.diagnosis.expose().clone(),
        patient.insurance.as_ref().map(|held| held.expose().clone()),
        patient.scan.as_ref().map(|held| held.expose().clone()),
    )
}

/// The first version of the two keys the models name.
fn first_keys() -> KeyManagerBuilder {
    KeyManager::builder()
        .with_local_key("pii", &[1; 32])
        .with_local_key("default", &[2; 32])
}

fn built(keys: KeyManagerBuilder) -> SharedKeyManager {
    Arc::new(keys.build().expect("a key manager"))
}

/// `pool`, sealing with the first version of both keys.
fn keyed(pool: &TypeqlPool) -> TypeqlPool {
    pool.clone().with_key_manager(built(first_keys()))
}

/// `pool`, holding a second version of the `pii` key beside the first.
fn rotated(pool: &TypeqlPool) -> TypeqlPool {
    let algorithm = EncryptionAlgorithm::default();
    let keys = first_keys().with_key_version("pii", 2, &[3; 32], algorithm);
    pool.clone().with_key_manager(built(keys))
}

/// `pool`, holding other material under the same key names.
fn rekeyed(pool: &TypeqlPool) -> TypeqlPool {
    let keys = KeyManager::builder()
        .with_local_key("pii", &[8; 32])
        .with_local_key("default", &[9; 32]);
    pool.clone().with_key_manager(built(keys))
}

/// `pool`, holding the `default` key and no `pii` key.
fn without_pii(pool: &TypeqlPool) -> TypeqlPool {
    let keys = KeyManager::builder().with_local_key("default", &[2; 32]);
    pool.clone().with_key_manager(built(keys))
}

/// Defines every model on `pool`, and answers it sealing with the first keys.
async fn clinic(pool: &TypeqlPool) -> TypeqlPool {
    pool.definition()
        .entity::<Patient>()
        .entity::<Inpatient>()
        .entity::<Doctor>()
        .relation::<Treatment>()
        .define()
        .await
        .expect("the schema is defined");
    keyed(pool)
}

/// The clinic, with `patient` stored.
async fn clinic_with(pool: &TypeqlPool, patient: &Patient) -> TypeqlPool {
    let clinic = clinic(pool).await;
    let stored = clinic.repository::<Patient>().insert(patient).await;
    stored.expect("stored");
    clinic
}

/// The strings `variable` takes in the answers of `query`.
async fn strings(pool: &TypeqlPool, query: Query, variable: &str) -> Vec<String> {
    let rows = pool
        .transaction(async |tx| tx.query(&query).await)
        .await
        .unwrap_or_else(|error: TypeqlError| panic!("the raw query failed: {error:?}"))
        .into_rows();
    rows.iter()
        .map(|row| match row.get(variable) {
            Some(Concept::Attribute {
                value: Value::String(text),
                ..
            }) => text.clone(),
            other => panic!("`${variable}` is no string: {other:?}"),
        })
        .collect()
}

/// What TypeDB holds under `attribute` for the patient called `name`.
async fn stored(pool: &TypeqlPool, name: &str, attribute: &str) -> String {
    let text =
        format!("match $e isa patient, has patient-name == $n, has {attribute} $s; select $s;");
    let query = Query::new(text).bind("n", Value::String(name.to_owned()));
    let mut found = strings(pool, query, "s").await;
    assert_eq!(found.len(), 1, "one `{attribute}` for {name}: {found:?}");
    found.remove(0)
}

/// Replaces what the patient called `name` owns under `attribute` with `ciphertext`.
async fn plant(pool: &TypeqlPool, name: &str, attribute: &str, ciphertext: String) {
    let text = format!(
        "match $e isa patient, has patient-name == $n, has {attribute} $old; \
         delete has $old of $e; insert $e has {attribute} == $c;"
    );
    let query = Query::new(text)
        .bind("n", Value::String(name.to_owned()))
        .bind("c", Value::String(ciphertext));
    let planted: TypeqlResult<_> = pool.transaction(async |tx| tx.query(&query).await).await;
    planted.expect("planted");
}

/// The envelope TypeDB holds under `attribute` for the patient called `name`: the key and the
/// version it names.
async fn envelope(pool: &TypeqlPool, name: &str, attribute: &str) -> (String, u32) {
    let stored = stored(pool, name, attribute).await;
    let sealed: EncryptedBytes = decode_envelope(&stored).expect("an envelope");
    (sealed.key_id().to_owned(), sealed.key_version())
}

/// Why `read` was refused: its error code, and the seal's refusal when it carries one.
fn refusal<T>(read: TypeqlResult<T>) -> (&'static str, Option<SealRefusal>) {
    let Err(refused) = read else {
        panic!("the read was not refused");
    };
    let seal = match &refused {
        TypeqlError::Sealed { refusal, .. } => Some(*refusal),
        _ => None,
    };
    (refused.error_code(), seal)
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! encryption_cases {
    ($with_pool:path) => {
        $crate::support::encryption::encryption_cases! {
            @each $with_pool;
            an_entity_with_encrypted_fields_round_trips,
            what_is_stored_for_an_encrypted_field_is_an_envelope_and_not_the_secret,
            an_update_seals_the_same_secret_as_another_ciphertext,
            a_pool_with_no_key_manager_neither_writes_nor_reads_an_encrypted_model,
            a_secret_does_not_open_under_other_key_material,
            a_secret_does_not_open_without_its_key,
            a_rotated_key_opens_what_its_old_version_sealed_and_seals_under_the_new,
            a_ciphertext_moved_onto_another_instance_does_not_open,
            a_ciphertext_moved_under_another_attribute_does_not_open,
            a_value_that_is_no_envelope_is_refused,
            a_typed_query_reads_secrets_and_asks_whether_one_is_there,
            a_subtype_round_trips_its_own_and_its_inherited_secrets,
            a_keyed_relation_round_trips_its_secret,
            a_transaction_seals_and_opens_with_its_pools_key_manager,
            the_generic_transaction_traits_seal_and_open,
            a_registry_hands_its_key_manager_to_the_pools_it_serves,
            a_hand_written_tuple_opens_the_secrets_of_the_entity_it_reads,
            a_hand_written_row_opens_the_secrets_of_a_subtype_and_of_a_relation,
            a_hand_written_query_reads_no_model_with_secrets_without_a_key_manager,
            a_hand_written_query_still_answers_the_envelope_of_an_attribute_it_selects,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::encryption::$case).await;
            }
        )*
    };
}
pub(crate) use encryption_cases;

pub async fn an_entity_with_encrypted_fields_round_trips(pool: TypeqlPool) {
    let ada = Patient {
        insurance: None,
        scan: Some(SecretBytes::new(vec![0, 159, 255])),
        ..patient("Ada", "influenza")
    };
    let clinic = clinic_with(&pool, &ada).await;
    let patients = clinic.repository::<Patient>();

    let found = patients.find(&ada.id).await.expect("read");
    let all = patients.all().await.expect("read");

    let expected = ("influenza".to_owned(), None, Some(vec![0, 159, 255]));
    assert_eq!(found.as_ref().map(exposed), Some(expected.clone()));
    assert_eq!(all.iter().map(exposed).collect::<Vec<_>>(), [expected]);
}

pub async fn what_is_stored_for_an_encrypted_field_is_an_envelope_and_not_the_secret(
    pool: TypeqlPool,
) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(&pool, &ada).await;

    let diagnosis = stored(&clinic, "Ada", "patient-diagnosis").await;
    let insurance = stored(&clinic, "Ada", "patient-insurance").await;

    assert!(!diagnosis.contains("influenza"), "{diagnosis}");
    assert!(!insurance.contains("Ada-INS"), "{insurance}");
    let named = envelope(&clinic, "Ada", "patient-diagnosis").await;
    assert_eq!(named, ("pii".to_owned(), 1));
    let named = envelope(&clinic, "Ada", "patient-insurance").await;
    assert_eq!(named, ("default".to_owned(), 1));
}

pub async fn an_update_seals_the_same_secret_as_another_ciphertext(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(&pool, &ada).await;
    let patients = clinic.repository::<Patient>();
    let before = stored(&clinic, "Ada", "patient-diagnosis").await;

    let renamed = Patient {
        insurance: None,
        ..ada.clone()
    };
    patients.update(&renamed).await.expect("updated");

    let after = stored(&clinic, "Ada", "patient-diagnosis").await;
    assert_ne!(before, after, "sealed anew");
    let found = patients.find(&ada.id).await.expect("read");
    let expected = ("influenza".to_owned(), None, None);
    assert_eq!(found.as_ref().map(exposed), Some(expected));
}

pub async fn a_pool_with_no_key_manager_neither_writes_nor_reads_an_encrypted_model(
    pool: TypeqlPool,
) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic(&pool).await;
    let keyless = pool.repository::<Patient>();

    let unwritten = keyless.insert(&ada).await;
    assert_eq!(refusal(unwritten), ("TYPEQL_031", None));
    assert_eq!(keyless.count().await.expect("counted"), 0);

    let stored = clinic.repository::<Patient>().insert(&ada).await;
    stored.expect("stored");
    assert_eq!(refusal(keyless.find(&ada.id).await).0, "TYPEQL_031");
    assert_eq!(refusal(keyless.all().await).0, "TYPEQL_031");
    assert_eq!(refusal(keyless.update(&ada).await).0, "TYPEQL_031");
}

pub async fn a_secret_does_not_open_under_other_key_material(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    clinic_with(&pool, &ada).await;

    let read = rekeyed(&pool).repository::<Patient>().find(&ada.id).await;

    assert_eq!(refusal(read), ("TYPEQL_032", Some(SealRefusal::Decrypt)));
}

pub async fn a_secret_does_not_open_without_its_key(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    clinic_with(&pool, &ada).await;
    let patients = without_pii(&pool).repository::<Patient>();

    let read = patients.find(&ada.id).await;
    let written = patients.insert(&patient("Bob", "measles")).await;

    let not_held = ("TYPEQL_032", Some(SealRefusal::KeyNotHeld));
    assert_eq!(refusal(read), not_held);
    assert_eq!(refusal(written), not_held);
    assert_eq!(patients.count().await.expect("counted"), 1);
}

pub async fn a_rotated_key_opens_what_its_old_version_sealed_and_seals_under_the_new(
    pool: TypeqlPool,
) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(&pool, &ada).await;
    let rotated = rotated(&pool);
    let patients = rotated.repository::<Patient>();

    let found = patients.find(&ada.id).await.expect("the old version opens");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ada)));

    patients.update(&ada).await.expect("sealed again");
    let named = envelope(&rotated, "Ada", "patient-diagnosis").await;
    assert_eq!(named, ("pii".to_owned(), 2));
    let found = patients.find(&ada.id).await.expect("the new version opens");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ada)));

    let old_only = clinic.repository::<Patient>().find(&ada.id).await;
    let not_held = ("TYPEQL_032", Some(SealRefusal::KeyNotHeld));
    assert_eq!(refusal(old_only), not_held);
}

pub async fn a_ciphertext_moved_onto_another_instance_does_not_open(pool: TypeqlPool) {
    let (ada, bob) = (patient("Ada", "influenza"), patient("Bob", "measles"));
    let clinic = clinic_with(&pool, &ada).await;
    let patients = clinic.repository::<Patient>();
    patients.insert(&bob).await.expect("stored");

    let hers = stored(&clinic, "Ada", "patient-diagnosis").await;
    plant(&clinic, "Bob", "patient-diagnosis", hers).await;

    let read = patients.find(&bob.id).await;
    assert_eq!(refusal(read), ("TYPEQL_032", Some(SealRefusal::Decrypt)));
    let untouched = patients.find(&ada.id).await.expect("read");
    assert_eq!(untouched.as_ref().map(exposed), Some(exposed(&ada)));
}

pub async fn a_ciphertext_moved_under_another_attribute_does_not_open(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    // Both under the `default` key and of the one instance: only the labels tell them apart.
    let ward = Inpatient {
        patient: patient("Eve", "asthma"),
        ward_note: Some(secret("bed 4")),
    };
    let inpatients = clinic.repository::<Inpatient>();
    inpatients.insert(&ward).await.expect("stored");

    let note = stored(&clinic, "Eve", "inpatient-ward-note").await;
    plant(&clinic, "Eve", "patient-insurance", note).await;

    let read = inpatients.find(&ward.patient.id).await;
    assert_eq!(refusal(read), ("TYPEQL_032", Some(SealRefusal::Decrypt)));
}

pub async fn a_value_that_is_no_envelope_is_refused(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(&pool, &ada).await;

    // What the marker of an encrypted field lets through, and still no envelope: TypeDB
    // refuses plain text there, so this is the nearest a hand-written query gets.
    let truncated = r#"{"ciphertext":"aW5mbHVlbnph","key_id":"pii"}"#;
    plant(&clinic, "Ada", "patient-diagnosis", truncated.to_owned()).await;

    let read = clinic.repository::<Patient>().find(&ada.id).await;
    assert_eq!(refusal(read), ("TYPEQL_032", Some(SealRefusal::Envelope)));
}

pub async fn a_typed_query_reads_secrets_and_asks_whether_one_is_there(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    let bob = Patient {
        insurance: None,
        ..patient("Bob", "measles")
    };
    let clinic = clinic_with(&pool, &ada).await;
    let patients = clinic.repository::<Patient>();
    patients.insert(&bob).await.expect("stored");

    let insured = patients.query().filter(|p| p.insurance.is_some());
    let insured = insured.all().await.expect("queried");
    let uninsured = patients.query().filter(|p| p.insurance.is_none());
    let uninsured = uninsured.all().await.expect("queried");

    assert_eq!(
        insured.iter().map(exposed).collect::<Vec<_>>(),
        [exposed(&ada)]
    );
    assert_eq!(
        uninsured.iter().map(exposed).collect::<Vec<_>>(),
        [exposed(&bob)]
    );
    let keyless = pool.repository::<Patient>().query().all().await;
    assert_eq!(refusal(keyless).0, "TYPEQL_031");
}

pub async fn a_subtype_round_trips_its_own_and_its_inherited_secrets(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    let ward = Inpatient {
        patient: patient("Eve", "asthma"),
        ward_note: Some(secret("bed 4")),
    };
    let inpatients = clinic.repository::<Inpatient>();
    inpatients.insert(&ward).await.expect("stored");

    let found = inpatients.find(&ward.patient.id).await.expect("read");
    let found = found.expect("stored");
    // A typed query of the supertype answers its subtypes' instances too, as the supertype.
    let as_patient = clinic.repository::<Patient>().query().all().await;
    let as_patient = as_patient.expect("queried");

    assert_eq!(exposed(&found.patient), exposed(&ward.patient));
    assert_eq!(
        found.ward_note.map(|note| note.expose_owned()),
        Some("bed 4".to_owned())
    );
    assert_eq!(
        as_patient.iter().map(exposed).collect::<Vec<_>>(),
        [exposed(&ward.patient)]
    );
    let note = stored(&clinic, "Eve", "inpatient-ward-note").await;
    assert!(!note.contains("bed 4"), "{note}");
}

pub async fn a_keyed_relation_round_trips_its_secret(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(&pool, &ada).await;
    let doctor = Doctor {
        id: "grace".to_owned(),
    };
    clinic
        .repository::<Doctor>()
        .insert(&doctor)
        .await
        .expect("stored");
    let treatment = Treatment {
        id: Uuid::new_v4(),
        patient: ada.id,
        doctor: doctor.id,
        notes: secret("rest"),
    };
    let treatments = clinic.relations::<Treatment>();
    treatments.insert(&treatment).await.expect("stored");

    let found = treatments.find(&treatment.id).await.expect("read");
    assert_eq!(
        found.map(|found| found.notes.expose_owned()),
        Some("rest".to_owned())
    );

    let revised = Treatment {
        notes: secret("fluids"),
        ..treatment.clone()
    };
    treatments.update(&revised).await.expect("updated");
    let all = treatments.all().await.expect("read");
    let notes: Vec<_> = all.iter().map(|one| one.notes.expose().clone()).collect();
    assert_eq!(notes, ["fluids"]);
    let keyless = pool.relations::<Treatment>().find(&treatment.id).await;
    assert_eq!(refusal(keyless).0, "TYPEQL_031");
}

pub async fn a_transaction_seals_and_opens_with_its_pools_key_manager(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    let ada = patient("Ada", "influenza");

    let read: TypeqlResult<_> = clinic
        .transaction(async |tx| {
            let patients = tx.repository::<Patient>();
            patients.insert(&ada).await?;
            patients.find(&ada.id).await
        })
        .await;

    let found = read.expect("committed");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ada)));
    let named = envelope(&clinic, "Ada", "patient-diagnosis").await;
    assert_eq!(named, ("pii".to_owned(), 1));
}

pub async fn the_generic_transaction_traits_seal_and_open(pool: TypeqlPool) {
    let clinic = clinic(&pool).await;
    let ada = patient("Ada", "influenza");

    let mut tx = Transactional::begin(&clinic, Snapshot)
        .await
        .expect("begun");

    let stored = RepositoryTransaction::insert(&mut tx, &ada).await;
    let found: Option<Patient> = tx.find(&ada.id).await.expect("read");
    Transaction::commit(tx).await.expect("committed");

    assert_eq!(exposed(&stored.expect("stored")), exposed(&ada));
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ada)));
}

pub async fn a_registry_hands_its_key_manager_to_the_pools_it_serves(pool: TypeqlPool) {
    let ada = patient("Ada", "influenza");
    clinic_with(&pool, &ada).await;
    let registry = TypeqlConnections::new(Some(pool.clone()), HashMap::new());
    let keyless = registry.repository::<Patient>().expect("routed");
    assert_eq!(refusal(keyless.find(&ada.id).await).0, "TYPEQL_031");

    let registry = registry.with_key_manager(built(first_keys()));
    assert!(registry.key_manager().is_some());
    let patients = registry.repository::<Patient>().expect("routed");

    let found = patients.find(&ada.id).await.expect("read");
    assert_eq!(found.as_ref().map(exposed), Some(exposed(&ada)));
}

/// An inpatient with the treatment they are given, as a hand-written query selects them.
#[derive(TypeqlRow)]
struct Admitted {
    w: Inpatient,
    t: Treatment,
}

/// The clinic, with Ada a patient, and Eve an inpatient whom Grace treats.
async fn ward(pool: &TypeqlPool) -> (TypeqlPool, Patient, Inpatient, Treatment) {
    let ada = patient("Ada", "influenza");
    let clinic = clinic_with(pool, &ada).await;
    let eve = Inpatient {
        patient: patient("Eve", "asthma"),
        ward_note: Some(secret("bed 4")),
    };
    let stored = clinic.repository::<Inpatient>().insert(&eve).await;
    stored.expect("stored");
    let grace = Doctor {
        id: "grace".to_owned(),
    };
    let stored = clinic.repository::<Doctor>().insert(&grace).await;
    stored.expect("stored");
    let treatment = Treatment {
        id: Uuid::new_v4(),
        patient: eve.patient.id,
        doctor: grace.id,
        notes: secret("rest"),
    };
    let stored = clinic.relations::<Treatment>().insert(&treatment).await;
    stored.expect("stored");
    (clinic, ada, eve, treatment)
}

/// The patients called `name`, each read whole into a tuple by a hand-written query.
async fn patients_called(pool: &TypeqlPool, name: &str) -> TypeqlResult<Vec<(Patient,)>> {
    let named = typeql! {
        match $p isa {Patient}, has {Patient::name} == {name};
        select $p;
    };
    pool.query(&named).tuples().await
}

/// Every inpatient with a treatment of theirs, each read whole into a row.
async fn admitted(pool: &TypeqlPool) -> TypeqlResult<Vec<Admitted>> {
    let treated = typeql! {
        match
            $w isa {Inpatient};
            $t isa {Treatment}, links ({Treatment::patient}: $w);
        select $w, $t;
    };
    pool.query(&treated).rows().await
}

pub async fn a_hand_written_tuple_opens_the_secrets_of_the_entity_it_reads(pool: TypeqlPool) {
    let (clinic, ada, _, _) = ward(&pool).await;

    let read = patients_called(&clinic, "Ada").await.expect("read");

    let read: Vec<_> = read.iter().map(|(patient,)| exposed(patient)).collect();
    assert_eq!(read, [exposed(&ada)]);
    // Inside a transaction the tuple is opened with the pool's key manager too.
    let inside: TypeqlResult<Vec<(Patient,)>> = clinic
        .transaction(async |tx| {
            let name = "Ada";
            let named = typeql! {
                match $p isa {Patient}, has {Patient::name} == {name};
                select $p;
            };
            tx.query(&named).tuples().await
        })
        .await;
    let inside: Vec<_> = inside
        .expect("read")
        .iter()
        .map(|(p,)| exposed(p))
        .collect();
    assert_eq!(inside, [exposed(&ada)]);
}

pub async fn a_hand_written_row_opens_the_secrets_of_a_subtype_and_of_a_relation(pool: TypeqlPool) {
    let (clinic, _, eve, treatment) = ward(&pool).await;

    let rows = admitted(&clinic).await.expect("read");

    let [row] = rows.as_slice() else {
        panic!("one inpatient is treated, not {}", rows.len());
    };
    assert_eq!(exposed(&row.w.patient), exposed(&eve.patient));
    let note = row.w.ward_note.as_ref().map(|note| note.expose().clone());
    assert_eq!(note, Some("bed 4".to_owned()));
    assert_eq!((row.t.id, row.t.patient), (treatment.id, eve.patient.id));
    assert_eq!(row.t.notes.expose(), "rest");
}

pub async fn a_hand_written_query_reads_no_model_with_secrets_without_a_key_manager(
    pool: TypeqlPool,
) {
    ward(&pool).await;

    let entity = patients_called(&pool, "Ada").await;
    let subtype_and_relation = admitted(&pool).await;

    assert_eq!(refusal(entity), ("TYPEQL_031", None));
    assert_eq!(refusal(subtype_and_relation), ("TYPEQL_031", None));
    let other_material = patients_called(&rekeyed(&pool), "Ada").await;
    let not_opened = ("TYPEQL_032", Some(SealRefusal::Decrypt));
    assert_eq!(refusal(other_material), not_opened);
}

pub async fn a_hand_written_query_still_answers_the_envelope_of_an_attribute_it_selects(
    pool: TypeqlPool,
) {
    let (clinic, _, _, _) = ward(&pool).await;

    let sealed = typeql!(
        "match $p isa patient, has patient-name == $n, has patient-diagnosis $d; select $d;",
        n = "Ada",
    );
    let selected: Vec<(String,)> = clinic.query(&sealed).tuples().await.expect("read");

    let [(envelope,)] = selected.as_slice() else {
        panic!("one diagnosis, not {}", selected.len());
    };
    assert!(!envelope.contains("influenza"), "{envelope}");
    let named: EncryptedBytes = decode_envelope(envelope).expect("an envelope");
    assert_eq!((named.key_id(), named.key_version()), ("pii", 1));
}

/// The marker of an encrypted field is the derive's: the same attribute type registered by
/// hand without it is one label declared two ways.
#[test]
fn the_marker_of_an_encrypted_field_is_not_declared_away_by_hand() {
    let diagnosis = <Patient as TypeqlEntity>::ATTRIBUTES[2];
    assert_eq!(diagnosis.constraints, [SealedField::MARKER]);
    let unmarked = AttributeType {
        constraints: &[],
        ..diagnosis
    };
    let schema = TypeqlSchema::new()
        .entity::<Patient>()
        .entity::<Inpatient>()
        .entity::<Doctor>()
        .relation::<Treatment>();
    assert!(schema.model().is_ok());

    let refused = schema
        .attribute_type(unmarked)
        .model()
        .expect_err("refused");

    assert!(
        matches!(
            &refused,
            TypeqlMigrationError::InvalidSchema { label, reason }
                if label == "patient-diagnosis" && reason.contains("declare it differently")
        ),
        "{refused:?}"
    );
}

/// The label `renamed_to` is refused under, when the registry says it was once `old`.
fn refused_rename(schema: &TypeqlSchema, old: &str, renamed_to: &str) -> String {
    match schema.clone().renamed(old, renamed_to).model() {
        Err(TypeqlMigrationError::InvalidSchema { label, reason }) => {
            assert!(reason.contains("ciphertexts"), "{reason}");
            label
        }
        other => panic!("not refused: {other:?}"),
    }
}

/// A subtype's instances hold its supertype's ciphertexts, so the subtype's model alone tells
/// the registry what cannot be renamed, with the supertype written out by hand.
#[test]
fn a_supertype_whose_secrets_a_subtype_holds_is_not_renamed() {
    let patient = <Patient as TypeqlEntity>::TYPE;
    let by_hand = <Patient as TypeqlEntity>::ATTRIBUTES
        .iter()
        .fold(TypeqlSchema::new().entity_type(patient), |schema, owned| {
            schema.attribute_type(*owned)
        });
    let schema = by_hand
        .entity::<Inpatient>()
        .entity::<Doctor>()
        .relation::<Treatment>();
    assert!(schema.model().is_ok());

    assert_eq!(refused_rename(&schema, "person", patient.label), "patient");
    let diagnosis = "patient-diagnosis";
    assert_eq!(
        refused_rename(&schema, "patient-illness", diagnosis),
        diagnosis
    );
    assert_eq!(
        refused_rename(&schema, "admitted", "inpatient"),
        "inpatient"
    );
    assert!(schema.renamed("physician", "doctor").model().is_ok());
}
