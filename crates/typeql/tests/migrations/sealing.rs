//! An encrypted field is told apart by the schema: its attribute type carries the marker of
//! one, so a stored field never becomes encrypted, or plain again, without its data moving.

use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::SealedField;
use fundamental_core::secrets::SecretString;
use fundamental_encryption::KeyManager;
use fundamental_macros::Entity;
use fundamental_typeql::migration::{
    MigrationFile, MigrationStep, SafetyTier, TypeqlMigrationError, TypeqlMigrations,
    TypeqlMigrator, TypeqlSchema, live_schema,
};
use fundamental_typeql::{TypeqlError, TypeqlPool};
use tempfile::TempDir;
use uuid::Uuid;

use super::{count, generate_and_apply, statements_of, try_write, write};

/// A patient whose diagnosis is stored as it is.
mod plain {
    use super::*;

    #[derive(Entity, Debug, Clone, PartialEq)]
    pub struct Patient {
        #[entity(id)]
        pub id: Uuid,
        pub diagnosis: String,
    }
}

/// The same patient, once the field's type says its diagnosis is a secret.
mod secret {
    use super::*;

    #[derive(Entity, Clone)]
    pub struct Patient {
        #[entity(id)]
        pub id: Uuid,
        pub diagnosis: SecretString,
    }
}

/// The patient while its diagnosis moves: the plain field, now optional so it can be emptied,
/// beside the encrypted one that takes its place.
mod moving {
    use super::*;

    #[derive(Entity, Clone)]
    pub struct Patient {
        #[entity(id)]
        pub id: Uuid,
        pub diagnosis: Option<String>,
        pub sealed_diagnosis: Option<SecretString>,
    }
}

/// The patient once every diagnosis has moved and the plain field is retired.
mod moved {
    use super::*;

    #[derive(Entity, Clone)]
    #[entity(retired(owns = ["patient-diagnosis"]))]
    pub struct Patient {
        #[entity(id)]
        pub id: Uuid,
        pub sealed_diagnosis: SecretString,
    }
}

fn plain_schema() -> TypeqlSchema {
    TypeqlSchema::new().entity::<plain::Patient>()
}

fn secret_schema() -> TypeqlSchema {
    TypeqlSchema::new().entity::<secret::Patient>()
}

fn moving_schema() -> TypeqlSchema {
    TypeqlSchema::new().entity::<moving::Patient>()
}

/// `pool`, with the key the secrets of these cases are sealed under.
fn keyed(pool: &TypeqlPool) -> TypeqlPool {
    let keys = KeyManager::builder().with_local_key("default", &[5; 32]);
    pool.clone()
        .with_key_manager(Arc::new(keys.build().expect("a key manager")))
}

fn ada() -> plain::Patient {
    plain::Patient {
        id: Uuid::new_v4(),
        diagnosis: "influenza".to_owned(),
    }
}

/// The statement that gives the attribute type `label`, which exists, the marker.
fn marking(label: &str) -> String {
    let marker = SealedField::MARKER;
    format!("define attribute {label} value string {marker};")
}

fn shown(steps: &[MigrationStep]) -> Vec<(&str, SafetyTier)> {
    steps
        .iter()
        .map(|step| (step.statement(), step.safety()))
        .collect()
}

/// What `migrations` refuses to generate, when it is a field that changed whether it is
/// encrypted: the report, once nothing was written.
fn resealing_refused(migrations: &TypeqlMigrations) -> String {
    let files = migrations.files().expect("files").len();
    let refused = migrations.generate("reseal").expect_err("refused");
    assert_eq!(refused.error_code(), "TYPEQL_MIG_012", "{refused:?}");
    let checked = migrations.check().expect_err("refused");
    assert_eq!(checked.error_code(), "TYPEQL_MIG_012", "{checked:?}");
    assert_eq!(migrations.files().expect("files").len(), files);
    match refused {
        TypeqlMigrationError::Resealed { report } => report,
        other => panic!("not a resealing: {other:?}"),
    }
}

pub async fn a_stored_field_that_became_encrypted_is_refused_and_moves_through_a_new_field(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, plain_schema(), dir.path(), "init").await;
    let ada = ada();
    let patients = pool.repository::<plain::Patient>();
    patients.insert(&ada).await.expect("stored");

    let sealed = TypeqlMigrations::new(secret_schema(), dir.path());
    let report = resealing_refused(&sealed);
    assert!(
        report.contains("\n  patient-diagnosis: the field became encrypted"),
        "{report}"
    );
    let found = patients.find(&ada.id).await.expect("read");
    assert_eq!(found, Some(ada.clone()));

    let clinic = keyed(pool);
    a_new_field_is_added_and_filled(&clinic, &dir).await;
    the_plain_field_is_retired(&clinic, &dir).await;
    let moved = clinic.repository::<moved::Patient>();
    let found = moved.find(&ada.id).await.expect("read").expect("stored");
    assert_eq!(found.sealed_diagnosis.expose_owned(), "influenza");
}

/// The first migration of the move, and the move itself: each value is written to the
/// encrypted field and taken from the plain one, through a repository.
async fn a_new_field_is_added_and_filled(clinic: &TypeqlPool, dir: &TempDir) {
    let both = TypeqlMigrations::new(moving_schema(), dir.path());
    both.generate("add_sealed_diagnosis").expect("generated");
    let marker = SealedField::MARKER;
    assert_eq!(
        statements_of(&both, 1),
        [
            format!("define attribute patient-sealed-diagnosis, value string {marker};"),
            "redefine patient owns patient-diagnosis @card(0..1);".to_owned(),
            "define patient owns patient-sealed-diagnosis @card(0..1);".to_owned(),
        ]
    );
    both.apply(clinic).await.expect("applied");

    let patients = clinic.repository::<moving::Patient>();
    for mut patient in patients.all().await.expect("read") {
        // One already moved holds no plain value: running this again moves nothing twice.
        if let Some(diagnosis) = patient.diagnosis.take() {
            patient.sealed_diagnosis = Some(SecretString::new(diagnosis));
            patients.update(&patient).await.expect("moved");
        }
    }
    assert_eq!(count(clinic, "$p has patient-diagnosis $d;").await, 0);
}

/// The second migration of the move: the plain field goes, and the encrypted one is required.
async fn the_plain_field_is_retired(clinic: &TypeqlPool, dir: &TempDir) {
    let schema = TypeqlSchema::new()
        .entity::<moved::Patient>()
        .retired("patient-diagnosis");
    generate_and_apply(clinic, schema.clone(), dir.path(), "retire_diagnosis").await;
    assert_eq!(
        live_schema(clinic).await.expect("read"),
        schema.model().expect("one schema")
    );
    let migrations = TypeqlMigrations::new(schema, dir.path());
    assert!(migrations.drift(clinic).await.expect("compared").is_empty());
}

pub async fn a_stored_field_that_is_no_longer_encrypted_is_refused_and_still_opens(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, secret_schema(), dir.path(), "init").await;
    let clinic = keyed(pool);
    let ada = secret::Patient {
        id: Uuid::new_v4(),
        diagnosis: SecretString::new("influenza".to_owned()),
    };
    let patients = clinic.repository::<secret::Patient>();
    patients.insert(&ada).await.expect("stored");

    let opened = TypeqlMigrations::new(plain_schema(), dir.path());
    let report = resealing_refused(&opened);
    assert!(
        report.contains("\n  patient-diagnosis: the field is no longer encrypted"),
        "{report}"
    );
    // The database is reported as holding the marker the models no longer want.
    let drift = opened.drift(pool).await.expect("compared");
    assert_eq!(
        shown(&drift),
        [(
            "undefine @regex from patient-diagnosis value string;",
            SafetyTier::Review
        )]
    );
    let found = patients.find(&ada.id).await.expect("read").expect("stored");
    assert_eq!(found.diagnosis.expose_owned(), "influenza");
}

pub async fn a_new_encrypted_field_is_migrated_in_with_its_marker_and_takes_only_ciphertext(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, plain_schema(), dir.path(), "init").await;
    let schema = moving_schema();
    generate_and_apply(pool, schema.clone(), dir.path(), "add_sealed_diagnosis").await;
    let migrations = TypeqlMigrations::new(schema.clone(), dir.path());

    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    migrations.check().expect("the models are their migrations");

    let clinic = keyed(pool);
    let bob = moving::Patient {
        id: Uuid::new_v4(),
        diagnosis: None,
        sealed_diagnosis: None,
    };
    let patients = clinic.repository::<moving::Patient>();
    patients.insert(&bob).await.expect("stored");
    let by_hand = try_write(
        pool,
        r#"match $p isa patient; insert $p has patient-sealed-diagnosis "measles";"#,
    )
    .await;
    let refused = by_hand.expect_err("plaintext is no envelope");
    assert!(
        matches!(&refused, TypeqlError::ValueConstraint { code, .. } if code == "CNT6"),
        "{refused:?}"
    );

    let sealed = moving::Patient {
        sealed_diagnosis: Some(SecretString::new("measles".to_owned())),
        ..bob
    };
    patients.update(&sealed).await.expect("sealed");
    let found = patients.find(&sealed.id).await.expect("read");
    let diagnosis = found.and_then(|patient| patient.sealed_diagnosis);
    assert_eq!(
        diagnosis.map(|secret| secret.expose_owned()).as_deref(),
        Some("measles")
    );
}

pub async fn a_database_that_holds_an_encrypted_field_unmarked_drifts_until_it_is_marked(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    // The database of the plain models stands for one that holds the field unmarked.
    generate_and_apply(pool, plain_schema(), dir.path(), "init").await;
    let stored = pool.repository::<plain::Patient>().insert(&ada()).await;
    stored.expect("stored");
    let sealed = TypeqlMigrations::new(secret_schema(), dir.path());

    let drift = sealed.drift(pool).await.expect("compared");
    let mark = marking("patient-diagnosis");
    assert_eq!(shown(&drift), [(mark.as_str(), SafetyTier::Review)]);

    // The server gives the marker only once nothing stored breaks it, and the refusal says
    // what is stored: plain text.
    let by_hand = MigrationFile::new("0002_mark", mark).expect("a migration");
    let migrator = TypeqlMigrator::new(pool.clone());
    let files = [sealed.files().expect("files").remove(0), by_hand];
    let refused = migrator.apply_all(&files).await.expect_err("plaintext");
    assert!(
        matches!(
            &refused,
            TypeqlMigrationError::StillPlain { cause, .. }
                if cause.server_code() == Some("CNT6")
        ),
        "{refused:?}"
    );
    write(pool, "match $p isa patient; delete $p;").await;
    migrator.apply_all(&files).await.expect("marked");
    assert!(sealed.drift(pool).await.expect("compared").is_empty());
}
