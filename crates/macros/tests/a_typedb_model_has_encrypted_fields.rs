//! A field whose type is a secret is stored as ciphertext: one `string` attribute, whose
//! plaintext is handed out apart from the model's values, and read back through what opens it.

use std::sync::Arc;

use fundamental_core::model::typeql::query::{FieldHandle, Predicate, Queryable, Var};
use fundamental_core::model::typeql::{
    Cardinality, DecodeRefusal, OpenSealed, OwnedValues, RolePlayers, SealRefusal, SealedField,
    Value, ValueType,
};
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
use fundamental_core::secrets::{SecretBytes, SecretString};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Treatment::patient))]
struct Patient {
    #[entity(id)]
    id: String,
    name: String,
    #[entity(encrypted = "pii")]
    diagnosis: SecretString,
    insurance: Option<SecretString>,
    #[entity(name = "scan", encrypted)]
    scan: Option<SecretBytes>,
}

/// Its supertype's secrets are its own, beside the one it adds.
#[derive(Entity)]
struct Inpatient {
    #[entity(sub)]
    patient: Patient,
    ward_note: Option<SecretString>,
}

#[derive(Entity)]
#[entity(plays(Treatment::doctor))]
struct Doctor {
    #[entity(id)]
    id: String,
}

/// Keyed, so its secret has an instance to be bound to.
#[derive(Relation)]
struct Treatment {
    #[relation(id)]
    id: String,
    #[relation(role(Patient))]
    patient: String,
    #[relation(role(Doctor))]
    doctor: String,
    notes: SecretString,
}

fn secret(text: &str) -> SecretString {
    SecretString::new(text.to_owned())
}

fn patient() -> Patient {
    Patient {
        id: "p1".to_owned(),
        name: "Ada".to_owned(),
        diagnosis: secret("flu"),
        insurance: Some(secret("INS-7")),
        scan: None,
    }
}

/// A sealed field as `(owner, attribute, key, key id)`, and its plaintext.
type Handed = (
    (
        &'static str,
        &'static str,
        Option<&'static str>,
        &'static str,
    ),
    Vec<u8>,
);

/// What `each_sealed` hands out, through `each`.
fn handed(each: impl FnOnce(&mut dyn FnMut(&SealedField, &[u8]))) -> Vec<Handed> {
    let mut handed = Vec::new();
    each(&mut |field, plaintext| {
        let sealed = (field.owner, field.attribute, field.key, field.key_id);
        handed.push((sealed, plaintext.to_vec()));
    });
    handed
}

/// Opens a "ciphertext" written as `<key>|<attribute>|<plaintext>`, for that key and attribute.
struct Marked;

impl OpenSealed for Marked {
    fn open(&self, field: &SealedField, key: &Value, stored: &str) -> Result<Vec<u8>, SealRefusal> {
        let Value::String(key) = key else {
            return Err(SealRefusal::NoKey);
        };
        stored
            .strip_prefix(&format!("{key}|{}|", field.attribute))
            .map(|plaintext| plaintext.as_bytes().to_vec())
            .ok_or(SealRefusal::Decrypt)
    }
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// What is stored for the patient `p1`, with `diagnosis` as its stored diagnosis.
fn stored(diagnosis: &str) -> OwnedValues {
    OwnedValues::new(vec![
        ("patient-diagnosis".to_owned(), text(diagnosis)),
        ("patient-id".to_owned(), text("p1")),
        ("patient-name".to_owned(), text("Ada")),
    ])
}

#[test]
fn an_encrypted_field_is_stored_as_one_string_attribute_under_its_label() {
    let owns = <Patient as TypeqlEntity>::TYPE.owns;
    let labels: Vec<_> = owns.iter().map(|owns| owns.attribute).collect();
    let expected = [
        "patient-id",
        "patient-name",
        "patient-diagnosis",
        "patient-insurance",
        "scan",
    ];
    assert_eq!(labels, expected);
    let cardinalities = [owns[2].cardinality, owns[3].cardinality];
    assert_eq!(cardinalities, [Cardinality::ONE, Cardinality::OPTIONAL]);
    assert!(!owns[2].key && !owns[2].unique && owns[2].constraints.is_empty());
    let declared = <Patient as TypeqlEntity>::ATTRIBUTES[2];
    assert_eq!(declared.value, ValueType::String);
    // The marker of an encrypted field: only an envelope is stored under the label.
    assert_eq!(declared.constraints, [SealedField::MARKER]);
    assert_eq!(
        declared.to_string(),
        r#"attribute patient-diagnosis, value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");"#
    );
}

#[test]
fn a_plaintext_is_never_handed_out_as_a_value() {
    let mut owned = Vec::new();
    patient().each_owned(&mut |label, value| owned.push((label, value)));
    assert_eq!(
        owned,
        [("patient-id", text("p1")), ("patient-name", text("Ada"))]
    );
}

#[test]
fn each_encrypted_field_that_holds_a_value_hands_out_its_plaintext_and_its_binding() {
    let patient = patient();
    let handed = handed(|visit| patient.each_sealed(visit));
    let key = Some("patient-id");
    assert_eq!(
        handed,
        [
            (
                ("patient", "patient-diagnosis", key, "pii"),
                b"flu".to_vec()
            ),
            (
                ("patient", "patient-insurance", key, "default"),
                b"INS-7".to_vec()
            ),
        ]
    );
}

#[test]
fn a_subtype_seals_what_it_inherits_under_its_supertype_and_its_own_under_itself() {
    let inpatient = Inpatient {
        patient: Patient {
            insurance: None,
            scan: Some(SecretBytes::new(vec![1, 2])),
            ..patient()
        },
        ward_note: Some(secret("bed 4")),
    };
    let handed = handed(|visit| inpatient.each_sealed(visit));
    let key = Some("patient-id");
    assert_eq!(
        handed,
        [
            (
                ("patient", "patient-diagnosis", key, "pii"),
                b"flu".to_vec()
            ),
            (("patient", "scan", key, "default"), vec![1, 2]),
            (
                ("inpatient", "inpatient-ward-note", key, "default"),
                b"bed 4".to_vec()
            ),
        ]
    );
}

#[test]
fn an_encrypted_field_is_read_back_through_what_opens_it_for_the_instances_key() {
    let mut owned = stored("p1|patient-diagnosis|flu").opened_by(Arc::new(Marked));
    let patient = Patient::from_owned(&mut owned).expect("opened");
    assert_eq!(patient.diagnosis.expose(), "flu");
    assert!(patient.insurance.is_none() && patient.scan.is_none());

    let mut moved = stored("p2|patient-diagnosis|flu").opened_by(Arc::new(Marked));
    let refused = Patient::from_owned(&mut moved).map(|_| ());
    let refusal = SealRefusal::Decrypt;
    let attribute = "patient-diagnosis";
    assert_eq!(refused, Err(DecodeRefusal::Sealed { attribute, refusal }));
}

#[test]
fn an_encrypted_field_is_refused_with_nothing_to_open_it() {
    let refused = Patient::from_owned(&mut stored("p1|patient-diagnosis|flu")).map(|_| ());
    assert_eq!(
        refused,
        Err(DecodeRefusal::Sealed {
            attribute: "patient-diagnosis",
            refusal: SealRefusal::NoKeyManager
        })
    );
}

#[test]
fn a_keyed_relation_seals_under_its_key_and_reads_its_secret_back() {
    let treatment = Treatment {
        id: "t1".to_owned(),
        patient: "p1".to_owned(),
        doctor: "d1".to_owned(),
        notes: secret("rest"),
    };
    let handed = handed(|visit| treatment.each_sealed(visit));
    let sealed = (
        "treatment",
        "treatment-notes",
        Some("treatment-id"),
        "default",
    );
    assert_eq!(handed, [(sealed, b"rest".to_vec())]);

    let mut players = RolePlayers::new(vec![
        ("patient".to_owned(), text("p1")),
        ("doctor".to_owned(), text("d1")),
    ]);
    let mut owned = OwnedValues::new(vec![
        ("treatment-id".to_owned(), text("t1")),
        (
            "treatment-notes".to_owned(),
            text("t1|treatment-notes|rest"),
        ),
    ])
    .opened_by(Arc::new(Marked));
    let read = <Treatment as TypeqlRelation>::from_parts(&mut players, &mut owned).expect("opened");
    assert_eq!(read.notes.expose(), "rest");
}

#[test]
fn the_handle_of_an_encrypted_field_asks_only_whether_a_value_is_there() {
    let patient = <Patient as Queryable>::Fields::at(Var::slot(0));
    assert_eq!(patient.diagnosis.attribute(), "patient-diagnosis");
    let owned = Predicate::Owns {
        owner: Var::slot(0),
        attribute: "patient-insurance",
    };
    assert_eq!(patient.insurance.is_some(), owned);
    assert_eq!(patient.insurance.is_none(), Predicate::Not(Box::new(owned)));
}
