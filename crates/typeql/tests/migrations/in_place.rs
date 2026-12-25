//! A stored field is converted in place between plain text and ciphertext, keeping its name
//! and its attribute's label, in three deploys: the old model, the model in transition, which
//! reads both, and the new model, whose migration is refused while a value was not converted.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::{SealedField, Value};
use fundamental_core::secrets::SecretString;
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::KeyManager;
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::migration::{
    TypeqlMigrationError, TypeqlMigrations, TypeqlSchema, live_schema,
};
use fundamental_typeql::{Concept, Query, TransactionKind, TypeqlError, TypeqlPool};
use tempfile::TempDir;

use super::{applied_names, generate_and_apply, statements_of};

/// A clinic's models at one stage of a conversion: a patient with a diagnosis, a subtype
/// that inherits it, and a keyed relation with notes. `$text` is the type of both fields, and
/// `$transition`, when there is one, what marks them. A stage that is a first deploy has a
/// `$fill`, which stores what the later stages find.
macro_rules! clinic {
    ($stage:ident, $text:ty $(, $transition:ident)? $(; $fill:ident)?) => {
        pub mod $stage {
            use super::*;

            #[derive(Entity, Clone)]
            #[entity(plays(Treatment::patient))]
            pub struct Patient {
                #[entity(id)]
                pub id: String,
                $(#[entity($transition)])?
                pub diagnosis: $text,
            }

            #[derive(Entity, Clone)]
            pub struct Inpatient {
                #[entity(sub)]
                pub patient: Patient,
                pub ward: String,
            }

            #[derive(Entity, Clone)]
            #[entity(plays(Treatment::doctor))]
            pub struct Doctor {
                #[entity(id)]
                pub id: String,
            }

            #[derive(Relation, Clone)]
            pub struct Treatment {
                #[relation(id)]
                pub id: String,
                #[relation(role(Patient))]
                pub patient: String,
                #[relation(role(Doctor))]
                pub doctor: String,
                $(#[relation($transition)])?
                pub notes: $text,
            }

            pub fn schema() -> TypeqlSchema {
                TypeqlSchema::new()
                    .entity::<Patient>()
                    .entity::<Inpatient>()
                    .entity::<Doctor>()
                    .relation::<Treatment>()
            }

            /// The patient keyed `id`, diagnosed with `diagnosis`.
            pub fn patient(id: &str, diagnosis: &str) -> Patient {
                Patient {
                    id: id.to_owned(),
                    diagnosis: <$text as Text>::of(diagnosis),
                }
            }

            $(
            /// Three patients, an inpatient and a treatment of the first patient, stored
            /// through `pool` as this stage writes them.
            pub async fn $fill(pool: &TypeqlPool) {
                let patients = ["p1", "p2", "p3"].map(|id| patient(id, &format!("flu-{id}")));
                let written = pool.repository::<Patient>().insert_many(&patients).await;
                written.expect("stored");
                let inpatient = Inpatient {
                    patient: patient("i1", "flu-i1"),
                    ward: "w4".to_owned(),
                };
                let written = pool.repository::<Inpatient>().insert(&inpatient).await;
                written.expect("stored");
                let doctor = Doctor {
                    id: "grace".to_owned(),
                };
                pool.repository::<Doctor>().insert(&doctor).await.expect("stored");
                let treatment = Treatment {
                    id: "t1".to_owned(),
                    patient: "p1".to_owned(),
                    doctor: "grace".to_owned(),
                    notes: <$text as Text>::of("rest"),
                };
                let written = pool.relations::<Treatment>().insert(&treatment).await;
                written.expect("stored");
            }
            )?
        }
    };
}

/// What a field of these models holds: text, plain or secret.
trait Text {
    fn of(text: &str) -> Self;
}

impl Text for String {
    fn of(text: &str) -> Self {
        text.to_owned()
    }
}

impl Text for SecretString {
    fn of(text: &str) -> Self {
        Self::new(text.to_owned())
    }
}

clinic!(plain, String; fill);
clinic!(sealing, SecretString, sealing);
clinic!(sealed, SecretString; fill);
clinic!(unsealing, String, unsealing);

/// `pool`, with the key the secrets of these cases are sealed under.
fn keyed(pool: &TypeqlPool) -> TypeqlPool {
    let keys = KeyManager::builder().with_local_key("default", &[5; 32]);
    pool.clone()
        .with_key_manager(Arc::new(keys.build().expect("a key manager")))
}

fn id(id: &str) -> String {
    id.to_owned()
}

/// What TypeDB holds in `$s` for the one answer of `pattern`.
async fn stored(pool: &TypeqlPool, pattern: &str) -> String {
    let query = Query::new(format!("match {pattern} select $s;"));
    let rows = pool
        .transaction(async |tx| tx.query(&query).await)
        .await
        .unwrap_or_else(|error: TypeqlError| panic!("`{pattern}` failed: {error:?}"))
        .into_rows();
    match rows.as_slice() {
        [row] => match row.get("s") {
            Some(Concept::Attribute {
                value: Value::String(text),
                ..
            }) => text.clone(),
            other => panic!("`$s` is no string: {other:?}"),
        },
        rows => panic!("`{pattern}` has {} answers", rows.len()),
    }
}

/// What is stored as the diagnosis of the patient keyed `id`.
async fn diagnosis(pool: &TypeqlPool, id: &str) -> String {
    let pattern = format!("$e isa patient, has patient-id \"{id}\", has patient-diagnosis $s;");
    stored(pool, &pattern).await
}

/// What a report counted: the values rewritten, skipped and failed.
fn counted(report: &ResealReport) -> (u64, u64, u64) {
    (report.rewritten(), report.skipped(), report.failed())
}

/// The statement that gives the attribute type `label` the constraint `marker`.
fn marking(
    verb: &str,
    label: &str,
    marker: fundamental_core::model::typeql::ValueConstraint,
) -> String {
    format!("{verb} attribute {label} value string {marker};")
}

/// The statement that counts the envelopes still stored under `label`.
fn guard(label: &str) -> String {
    let envelope = SealedField::ENVELOPE.replace('"', "\\\"");
    format!("match $sealed isa {label}; $sealed like \"{envelope}\"; reduce $still_sealed = count;")
}

/// A stage of a conversion whose models are in transition: what counts and converts the
/// values of its three models, through a pool that has the keys.
trait Stage {
    /// How many patients, inpatients and treatments still hold a value to convert.
    async fn left(clinic: &TypeqlPool) -> [u64; 3];

    /// A run over the patients, as `options` cut it.
    async fn run(clinic: &TypeqlPool, options: &ResealOptions) -> ResealReport;

    /// What a run over the inpatients, then one over the treatments, counted.
    async fn run_others(clinic: &TypeqlPool) -> [(u64, u64, u64); 2];
}

/// Implements [`Stage`] for `$stage`, whose models count with `$count` and convert with
/// `$convert`.
macro_rules! stage {
    ($name:ident, $stage:ident, $count:ident, $convert:ident) => {
        struct $name;

        impl Stage for $name {
            async fn left(clinic: &TypeqlPool) -> [u64; 3] {
                let patients = clinic.repository::<$stage::Patient>().$count().await;
                let inpatients = clinic.repository::<$stage::Inpatient>().$count().await;
                let treatments = clinic.relations::<$stage::Treatment>().$count().await;
                [patients, inpatients, treatments].map(|count| count.expect("counted"))
            }

            async fn run(clinic: &TypeqlPool, options: &ResealOptions) -> ResealReport {
                let patients = clinic.repository::<$stage::Patient>();
                patients.$convert(options).await.expect("converted")
            }

            async fn run_others(clinic: &TypeqlPool) -> [(u64, u64, u64); 2] {
                let all = ResealOptions::new();
                let inpatients = clinic.repository::<$stage::Inpatient>();
                let inpatients = inpatients.$convert(&all).await;
                let treatments = clinic.relations::<$stage::Treatment>();
                let treatments = treatments.$convert(&all).await;
                [inpatients, treatments].map(|report| counted(&report.expect("converted")))
            }
        }
    };
}

stage!(Sealing, sealing, stored_plain, seal_stored);
stage!(Unsealing, unsealing, stored_sealed, open_stored);

/// Where a deploy's migration is generated and applied.
struct Deploy<'a> {
    pool: &'a TypeqlPool,
    dir: &'a Path,
}

impl Deploy<'_> {
    /// Generates the migration `name` for `schema`, which holds exactly `statements`, and
    /// applies it: the database then holds the schema of the models, and nothing drifts.
    async fn migrate(&self, schema: TypeqlSchema, name: &str, statements: &[String]) {
        let model = schema.model().expect("one schema");
        let migrations = TypeqlMigrations::new(schema, self.dir);
        migrations.generate(name).expect("generated");
        let last = migrations.files().expect("files").len() - 1;
        assert_eq!(statements_of(&migrations, last), statements);
        migrations.apply(self.pool).await.expect("applied");
        assert!(
            migrations
                .drift(self.pool)
                .await
                .expect("compared")
                .is_empty()
        );
        assert_eq!(live_schema(self.pool).await.expect("read"), model);
    }
}

pub async fn a_stored_field_is_encrypted_in_place_in_three_deploys(pool: TypeqlPool) {
    let dir = TempDir::new().expect("a directory");
    let deploy = Deploy {
        pool: &pool,
        dir: dir.path(),
    };
    // The first deploy: the field is a plain `String`.
    generate_and_apply(&pool, plain::schema(), dir.path(), "init").await;
    plain::fill(&pool).await;

    // The second: the field is a secret marked `sealing`, and its attribute type says so.
    let clinic = keyed(&pool);
    let marked = [
        marking("define", "patient-diagnosis", SealedField::SEALING),
        marking("define", "treatment-notes", SealedField::SEALING),
    ];
    let transition = deploy.migrate(sealing::schema(), "seal_in_place", &marked);
    transition.await;
    the_models_in_transition_read_both_and_write_ciphertext(&clinic).await;
    a_run_stops_and_goes_on_where_it_stopped::<Sealing>(&clinic).await;
    every_model_is_converted_through_its_own_repository::<Sealing>(&clinic).await;

    // The third: `sealing` is gone, and the migration gives the marker of an encrypted field.
    let held = [
        marking("redefine", "patient-diagnosis", SealedField::MARKER),
        marking("redefine", "treatment-notes", SealedField::MARKER),
    ];
    deploy.migrate(sealed::schema(), "sealed", &held).await;
    the_encrypted_models_read_everything(&clinic).await;
}

async fn the_models_in_transition_read_both_and_write_ciphertext(clinic: &TypeqlPool) {
    let patients = clinic.repository::<sealing::Patient>();
    let found = patients
        .find(&id("p1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis.expose(), "flu-p1");
    assert_eq!(diagnosis(clinic, "p1").await, "flu-p1");

    let revised = sealing::patient("p2", "revised");
    patients.update(&revised).await.expect("written");
    let written = diagnosis(clinic, "p2").await;
    assert!(SealedField::is_envelope(&written), "{written}");
    let found = patients
        .find(&id("p2"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis.expose(), "revised");

    let inpatients = clinic.repository::<sealing::Inpatient>();
    let found = inpatients
        .find(&id("i1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.patient.diagnosis.expose(), "flu-i1");
    let treatments = clinic.relations::<sealing::Treatment>();
    let found = treatments
        .find(&id("t1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.notes.expose(), "rest");
}

async fn the_encrypted_models_read_everything(clinic: &TypeqlPool) {
    let patients = clinic.repository::<sealed::Patient>();
    let mut all = patients.all().await.expect("every value opens");
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let diagnoses: Vec<_> = all.iter().map(|p| p.diagnosis.expose().as_str()).collect();
    assert_eq!(diagnoses, ["flu-p1", "revised", "flu-p3"]);
    let inpatients = clinic.repository::<sealed::Inpatient>();
    let found = inpatients
        .find(&id("i1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.patient.diagnosis.expose(), "flu-i1");
    let treatments = clinic.relations::<sealed::Treatment>();
    let found = treatments
        .find(&id("t1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.notes.expose(), "rest");

    // The server now holds the field to ciphertext: code that still writes plain text fails.
    let old_code = clinic.repository::<plain::Patient>();
    let refused = old_code.insert(&plain::patient("p9", "measles")).await;
    let refused = refused.expect_err("plain text is no envelope");
    assert_eq!(refused.server_code(), Some("CNT6"), "{refused:?}");
}

pub async fn the_marker_of_a_field_sealed_in_place_is_refused_while_plain_text_is_stored(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, plain::schema(), dir.path(), "init").await;
    generate_and_apply(pool, sealing::schema(), dir.path(), "seal_in_place").await;
    let clinic = keyed(pool);
    let old_code = pool.repository::<plain::Patient>();
    let p1 = plain::patient("p1", "flu-p1");
    old_code.insert(&p1).await.expect("stored");
    let finished = TypeqlMigrations::new(sealed::schema(), dir.path());
    finished.generate("sealed").expect("generated");

    // Applied before anything was sealed.
    refused_while_plain(&finished, pool).await;
    let all = ResealOptions::new();
    let first = counted(&Sealing::run(&clinic, &all).await);

    // Code of the first deploy is still running, and writes plain text after the run.
    let p2 = plain::patient("p2", "flu-p2");
    old_code.insert(&p2).await.expect("stored");
    refused_while_plain(&finished, pool).await;

    let second = counted(&Sealing::run(&clinic, &all).await);
    assert_eq!([first, second], [(1, 0, 0), (1, 0, 0)]);
    let applied = finished.apply(pool).await.expect("applied");
    assert_eq!(applied, ["0003_sealed"]);
    let found = clinic.repository::<sealed::Patient>().find(&id("p2")).await;
    let found = found.expect("read").expect("stored");
    assert_eq!(found.diagnosis.expose(), "flu-p2");
}

/// Applies `finished`, whose last file gives the marker of an encrypted field, and checks
/// that it is refused for the plain text stored, with nothing applied.
async fn refused_while_plain(finished: &TypeqlMigrations, pool: &TypeqlPool) {
    let refused = finished
        .apply(pool)
        .await
        .expect_err("plain text is stored");
    assert!(
        matches!(
            &refused,
            TypeqlMigrationError::StillPlain { name, step: 1, cause, .. }
                if name == "0003_sealed" && cause.server_code() == Some("CNT6")
        ),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "TYPEQL_MIG_020");
    assert_eq!(refused.http_status_code(), 409);
    let said = refused.developer_message().expect("a message").into_owned();
    assert!(said.contains("`seal_stored`"), "{said}");
    assert_eq!(
        applied_names(pool).await,
        ["0001_init", "0002_seal_in_place"]
    );
}

pub async fn a_stored_field_is_decrypted_in_place_in_three_deploys(pool: TypeqlPool) {
    let dir = TempDir::new().expect("a directory");
    let deploy = Deploy {
        pool: &pool,
        dir: dir.path(),
    };
    // The first deploy: the field is encrypted.
    generate_and_apply(&pool, sealed::schema(), dir.path(), "init").await;
    let clinic = keyed(&pool);
    sealed::fill(&clinic).await;

    // The second: the field is a `String` marked `unsealing`, and its attribute type says so.
    let marked = [
        marking("redefine", "patient-diagnosis", SealedField::UNSEALING),
        marking("redefine", "treatment-notes", SealedField::UNSEALING),
    ];
    let transition = deploy.migrate(unsealing::schema(), "open_in_place", &marked);
    transition.await;
    the_models_in_transition_read_both_and_write_plain_text(&clinic).await;
    a_run_stops_and_goes_on_where_it_stopped::<Unsealing>(&clinic).await;
    every_model_is_converted_through_its_own_repository::<Unsealing>(&clinic).await;

    // The third: `unsealing` is gone, and the migration checks before it takes the marker.
    let checked = [
        guard("patient-diagnosis"),
        "undefine @regex from patient-diagnosis value string;".to_owned(),
        guard("treatment-notes"),
        "undefine @regex from treatment-notes value string;".to_owned(),
    ];
    deploy.migrate(plain::schema(), "opened", &checked).await;
    the_plain_models_read_everything_without_a_key(&pool).await;
}

async fn the_models_in_transition_read_both_and_write_plain_text(clinic: &TypeqlPool) {
    let patients = clinic.repository::<unsealing::Patient>();
    let found = patients
        .find(&id("p1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis, "flu-p1");
    let kept = diagnosis(clinic, "p1").await;
    assert!(
        SealedField::is_envelope(&kept),
        "a read rewrites nothing: {kept}"
    );

    let revised = unsealing::patient("p2", "revised");
    patients.update(&revised).await.expect("written");
    assert_eq!(diagnosis(clinic, "p2").await, "revised");
    let found = patients
        .find(&id("p2"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.diagnosis, "revised");

    let inpatients = clinic.repository::<unsealing::Inpatient>();
    let found = inpatients
        .find(&id("i1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.patient.diagnosis, "flu-i1");
    let treatments = clinic.relations::<unsealing::Treatment>();
    let found = treatments
        .find(&id("t1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.notes, "rest");
}

/// A run of `S` over the patients stops where its options say, goes on where it stopped, and
/// finds nothing the third time: two of the three patients hold a value to convert.
async fn a_run_stops_and_goes_on_where_it_stopped<S: Stage>(clinic: &TypeqlPool) {
    assert_eq!(S::left(clinic).await, [2, 1, 1]);
    let stopped = ResealOptions::new().with_batch_size(1).with_max_batches(1);
    let first = S::run(clinic, &stopped).await;
    assert_eq!((counted(&first), first.complete()), ((1, 0, 0), false));
    assert_eq!(S::left(clinic).await, [1, 1, 1]);
    let rest = S::run(clinic, &ResealOptions::new()).await;
    assert_eq!((counted(&rest), rest.is_clean()), ((1, 0, 0), true));
    let before = diagnosis(clinic, "p1").await;
    let again = S::run(clinic, &ResealOptions::new()).await;
    assert_eq!((counted(&again), again.batches()), ((0, 0, 0), 0));
    assert_eq!(diagnosis(clinic, "p1").await, before, "converted once");
}

/// The subtype and the relation are converted through their own repositories.
async fn every_model_is_converted_through_its_own_repository<S: Stage>(clinic: &TypeqlPool) {
    assert_eq!(S::run_others(clinic).await, [(1, 0, 0), (1, 0, 0)]);
    assert_eq!(S::left(clinic).await, [0, 0, 0]);
}

async fn the_plain_models_read_everything_without_a_key(pool: &TypeqlPool) {
    let mut all = pool
        .repository::<plain::Patient>()
        .all()
        .await
        .expect("read");
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let diagnoses: Vec<_> = all.iter().map(|p| p.diagnosis.as_str()).collect();
    assert_eq!(diagnoses, ["flu-p1", "revised", "flu-p3"]);
    let inpatients = pool.repository::<plain::Inpatient>();
    let found = inpatients
        .find(&id("i1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.patient.diagnosis, "flu-i1");
    let treatments = pool.relations::<plain::Treatment>();
    let found = treatments
        .find(&id("t1"))
        .await
        .expect("read")
        .expect("stored");
    assert_eq!(found.notes, "rest");
}

pub async fn the_marker_of_a_field_opened_in_place_is_kept_while_an_envelope_is_stored(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, sealed::schema(), dir.path(), "init").await;
    generate_and_apply(pool, unsealing::schema(), dir.path(), "open_in_place").await;
    let clinic = keyed(pool);
    let old_code = clinic.repository::<sealed::Patient>();
    let p1 = sealed::patient("p1", "flu-p1");
    old_code.insert(&p1).await.expect("stored");
    let finished = TypeqlMigrations::new(plain::schema(), dir.path());
    finished.generate("opened").expect("generated");

    // Applied before anything was opened.
    refused_while_sealed(&finished, pool).await;
    let all = ResealOptions::new();
    let first = counted(&Unsealing::run(&clinic, &all).await);

    // Code of the first deploy is still running, and writes ciphertext after the run.
    let p2 = sealed::patient("p2", "flu-p2");
    old_code.insert(&p2).await.expect("stored");
    refused_while_sealed(&finished, pool).await;

    let second = counted(&Unsealing::run(&clinic, &all).await);
    assert_eq!([first, second], [(1, 0, 0), (1, 0, 0)]);
    let applied = finished.apply(pool).await.expect("applied");
    assert_eq!(applied, ["0003_opened"]);
    let found = pool.repository::<plain::Patient>().find(&id("p2")).await;
    assert_eq!(found.expect("read").expect("stored").diagnosis, "flu-p2");
}

/// Applies `finished`, whose last file takes the marker of a transition away, and checks that
/// it is refused for the one envelope stored, with nothing applied.
async fn refused_while_sealed(finished: &TypeqlMigrations, pool: &TypeqlPool) {
    let refused = finished
        .apply(pool)
        .await
        .expect_err("an envelope is stored");
    assert!(
        matches!(
            &refused,
            TypeqlMigrationError::StillSealed { name, step: 1, total: 4, attribute, count: 1 }
                if name == "0003_opened" && attribute == "patient-diagnosis"
        ),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "TYPEQL_MIG_021");
    assert_eq!(refused.http_status_code(), 409);
    let said = refused.developer_message().expect("a message").into_owned();
    assert!(said.contains("`open_stored`"), "{said}");
    assert_eq!(
        applied_names(pool).await,
        ["0001_init", "0002_open_in_place"]
    );
    // The markers are still there: the schema is as the migration found it.
    assert_eq!(finished.drift(pool).await.expect("compared").len(), 4);
}

pub async fn no_write_commits_while_a_migration_holds_the_schema(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, plain::schema(), dir.path(), "init").await;
    let patients = pool.repository::<plain::Patient>();

    let migrating = pool.begin(TransactionKind::Schema).await;
    let migrating = migrating.expect("the schema lock");
    let beside = plain::patient("p1", "flu-p1");
    let written = tokio::time::timeout(Duration::from_secs(2), patients.insert(&beside)).await;
    assert!(
        !matches!(written, Ok(Ok(()))),
        "a write committed beside a schema transaction"
    );
    migrating.rollback().await.expect("released");

    patients
        .insert(&plain::patient("p2", "flu-p2"))
        .await
        .expect("stored");
    let stored: Vec<String> = patients
        .all()
        .await
        .expect("read")
        .into_iter()
        .map(|patient| patient.id)
        .collect();
    assert_eq!(
        stored,
        ["p2"],
        "the write beside the schema transaction left nothing"
    );
}
