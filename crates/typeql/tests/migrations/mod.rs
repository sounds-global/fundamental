//! The models are the schema: what every TypeDB backend owes the migrations generated from
//! them, as bodies that take a pool on an empty database of their own, with data written into
//! it as each case goes.
//!
//! A test binary supplies the pools and lists the cases once, with [`migration_cases`].

use std::path::Path;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::{
    AttributeType, Cardinality, EntityType, Owns, Plays, RelationType, Role, ValueConstraint,
    ValueType,
};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::migration::{
    MigrationFile, SafetyTier, TypeqlMigrationError, TypeqlMigrations, TypeqlMigrator,
    TypeqlSchema, live_schema,
};
use fundamental_typeql::{Query, TypeqlError, TypeqlPool};
use tempfile::TempDir;
use uuid::Uuid;

mod in_place;
mod regex;
mod sealing;
mod spelling_table;
mod spellings;
mod values;

pub use in_place::{
    a_stored_field_is_decrypted_in_place_in_three_deploys,
    a_stored_field_is_encrypted_in_place_in_three_deploys,
    no_write_commits_while_a_migration_holds_the_schema,
    the_marker_of_a_field_opened_in_place_is_kept_while_an_envelope_is_stored,
    the_marker_of_a_field_sealed_in_place_is_refused_while_plain_text_is_stored,
};
pub use regex::{
    a_regex_stored_with_its_backslashes_doubled_is_redefined_as_the_model_means_it,
    a_regex_with_backslashes_constrains_what_is_written_after_a_define,
    a_regex_with_backslashes_constrains_what_is_written_after_its_migration,
};
pub use sealing::{
    a_database_that_holds_an_encrypted_field_unmarked_drifts_until_it_is_marked,
    a_new_encrypted_field_is_migrated_in_with_its_marker_and_takes_only_ciphertext,
    a_stored_field_that_became_encrypted_is_refused_and_moves_through_a_new_field,
    a_stored_field_that_is_no_longer_encrypted_is_refused_and_still_opens,
};
pub use spellings::{
    a_literal_the_server_refuses_is_refused_where_it_is_defined,
    every_spelling_of_a_value_is_read_back_as_the_model_after_a_define,
    every_spelling_of_a_value_is_read_back_as_the_model_after_its_migration,
};
pub use values::{
    a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_a_define,
    a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_its_migration,
};

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it. `$with_two_pools` is an
/// `async fn(impl AsyncFnOnce(TypeqlPool, TypeqlPool))`: two connections of their own to one
/// empty database, for the case of two runners.
macro_rules! migration_cases {
    ($with_pool:path, $with_two_pools:path) => {
        $crate::migrations::migration_cases! {
            @each $with_pool;
            a_fresh_database_is_migrated_to_what_the_derived_models_declare,
            applying_again_runs_nothing_and_records_nothing_more,
            an_optional_attribute_is_added_beside_the_data_stored,
            a_cardinality_the_data_breaks_fails_at_commit_and_leaves_everything_as_it_was,
            a_statement_the_data_breaks_names_its_step_and_applies_nothing_of_the_file,
            a_renamed_type_and_role_keep_their_data,
            a_retired_type_is_removed_once_its_instances_are_gone,
            an_applied_file_that_was_edited_is_refused,
            the_database_drifts_from_the_models_until_their_migration_is_applied,
            every_kind_of_change_is_a_statement_the_server_accepts,
            a_function_is_defined_redefined_and_undefined_by_migrations,
            a_function_that_recurses_through_a_negation_fails_the_migration_at_commit,
            declaring_a_model_soft_deletable_migrates_its_marker_in_beside_the_data_stored,
            a_stored_field_that_became_encrypted_is_refused_and_moves_through_a_new_field,
            a_stored_field_that_is_no_longer_encrypted_is_refused_and_still_opens,
            a_new_encrypted_field_is_migrated_in_with_its_marker_and_takes_only_ciphertext,
            a_database_that_holds_an_encrypted_field_unmarked_drifts_until_it_is_marked,
            a_stored_field_is_encrypted_in_place_in_three_deploys,
            the_marker_of_a_field_sealed_in_place_is_refused_while_plain_text_is_stored,
            a_stored_field_is_decrypted_in_place_in_three_deploys,
            the_marker_of_a_field_opened_in_place_is_kept_while_an_envelope_is_stored,
            no_write_commits_while_a_migration_holds_the_schema,
            a_regex_with_backslashes_constrains_what_is_written_after_a_define,
            a_regex_with_backslashes_constrains_what_is_written_after_its_migration,
            a_regex_stored_with_its_backslashes_doubled_is_redefined_as_the_model_means_it,
            a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_a_define,
            a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_its_migration,
            every_spelling_of_a_value_is_read_back_as_the_model_after_a_define,
            every_spelling_of_a_value_is_read_back_as_the_model_after_its_migration,
            a_literal_the_server_refuses_is_refused_where_it_is_defined,
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn two_runners_starting_at_once_apply_each_migration_exactly_once() {
            $with_two_pools(
                $crate::migrations::two_runners_starting_at_once_apply_each_migration_exactly_once,
            )
            .await;
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::migrations::$case).await;
            }
        )*
    };
}
pub(crate) use migration_cases;

/// Runs `query` in a write transaction of its own.
async fn write(pool: &TypeqlPool, query: &'static str) {
    try_write(pool, query)
        .await
        .unwrap_or_else(|error| panic!("`{query}` failed: {error:?}"));
}

/// Runs the write `query` in a transaction of its own, and answers what refused it.
async fn try_write(pool: &TypeqlPool, query: &'static str) -> Result<(), TypeqlError> {
    pool.transaction(async |tx| tx.query(&Query::new(query)).await.map(|_| ()))
        .await
}

/// How many answers `pattern` has.
async fn count(pool: &TypeqlPool, pattern: &str) -> usize {
    let query = Query::new(format!("match {pattern}"));
    pool.transaction(async |tx| tx.query(&query).await)
        .await
        .unwrap_or_else(|error: TypeqlError| panic!("`{pattern}` failed: {error:?}"))
        .into_rows()
        .len()
}

async fn applied_names(pool: &TypeqlPool) -> Vec<String> {
    TypeqlMigrator::new(pool.clone())
        .applied()
        .await
        .expect("the ledger is read")
        .iter()
        .map(|applied| applied.name().to_owned())
        .collect()
}

/// Writes the next migration of `schema` into `dir` and applies it to `pool`'s database.
async fn generate_and_apply(pool: &TypeqlPool, schema: TypeqlSchema, dir: &Path, name: &str) {
    let migrations = TypeqlMigrations::new(schema, dir);
    migrations
        .generate(name)
        .expect("generated")
        .expect("something to write");
    migrations.apply(pool).await.expect("applied");
}

const fn attribute(label: &'static str, value: ValueType) -> AttributeType {
    AttributeType {
        label,
        sub: None,
        is_abstract: false,
        value,
        constraints: &[],
        independent: false,
    }
}

const fn owns(attribute: &'static str, cardinality: Cardinality) -> Owns {
    Owns {
        attribute,
        cardinality,
        key: false,
        unique: false,
        constraints: &[],
    }
}

const fn key(attribute: &'static str) -> Owns {
    Owns {
        key: true,
        unique: true,
        ..owns(attribute, Cardinality::ONE)
    }
}

const fn role(name: &'static str, cardinality: Cardinality) -> Role {
    Role {
        name,
        specialises: None,
        is_abstract: false,
        cardinality,
    }
}

const fn entity(label: &'static str, owns: &'static [Owns], plays: &'static [Plays]) -> EntityType {
    EntityType {
        label,
        sub: None,
        is_abstract: false,
        owns,
        plays,
    }
}

const fn relation(label: &'static str, relates: &'static [Role]) -> RelationType {
    RelationType {
        label,
        sub: None,
        is_abstract: false,
        relates,
        owns: &[],
        plays: &[],
    }
}

const PID: AttributeType = attribute("pid", ValueType::String);
const NICK: AttributeType = attribute("nick", ValueType::String);
const AGE: AttributeType = attribute("age", ValueType::Integer);
const EMPLOYEE: Plays = Plays {
    relation: "employment",
    role: "employee",
};
const EMPLOYER: Plays = Plays {
    relation: "employment",
    role: "employer",
};
const EMPLOYMENT: RelationType = relation(
    "employment",
    &[
        role("employee", Cardinality::ONE),
        role("employer", Cardinality::MANY),
    ],
);
const COMPANY: EntityType = entity("company", &[key("pid")], &[EMPLOYER]);

/// The schema every data case starts from: a person with a key and any number of nicks,
/// employed by companies.
fn people(person_owns: &'static [Owns]) -> TypeqlSchema {
    TypeqlSchema::new()
        .attribute_type(PID)
        .attribute_type(NICK)
        .entity_type(entity("person", person_owns, &[EMPLOYEE]))
        .entity_type(COMPANY)
        .relation_type(EMPLOYMENT)
}

const MANY_NICKS: &[Owns] = &[key("pid"), owns("nick", Cardinality::MANY)];

/// `people(MANY_NICKS)` applied, with Ada (two nicks) employed by Acme.
async fn people_with_data(pool: &TypeqlPool, dir: &Path) {
    generate_and_apply(pool, people(MANY_NICKS), dir, "init").await;
    write(
        pool,
        r#"insert $p isa person, has pid "ada", has nick "countess", has nick "ada";
           $c isa company, has pid "acme"; $e isa employment, links (employee: $p, employer: $c);"#,
    )
    .await;
}

mod derived {
    use super::*;

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(plays(Employment::employee))]
    pub struct Person {
        #[entity(id)]
        pub id: Uuid,
        pub name: String,
        pub nickname: Option<String>,
    }

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(plays(Employment::employer))]
    pub struct Company {
        #[entity(id)]
        pub id: String,
    }

    #[derive(Relation, Debug, PartialEq)]
    pub struct Employment {
        #[relation(role(Person))]
        pub employee: Uuid,
        #[relation(role(Company))]
        pub employer: String,
        pub since: i64,
    }
}

pub async fn a_fresh_database_is_migrated_to_what_the_derived_models_declare(pool: TypeqlPool) {
    use derived::{Company, Employment, Person};
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let schema = TypeqlSchema::new()
        .entity::<Person>()
        .entity::<Company>()
        .relation::<Employment>();
    let migrations = TypeqlMigrations::new(schema.clone(), dir.path());

    let written = migrations.generate("init").expect("generated");
    assert_eq!(written, Some(dir.path().join("typeql/0001_init.up.tql")));
    let applied = migrations.apply(pool).await.expect("applied");

    assert_eq!(applied, ["0001_init"]);
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    migrations.check().expect("the models are their migrations");
    let ada = Person {
        id: Uuid::new_v4(),
        name: "Ada".to_owned(),
        nickname: None,
    };
    let people = pool.repository::<Person>();
    people.insert(&ada).await.expect("stored");
    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada));
}

pub async fn applying_again_runs_nothing_and_records_nothing_more(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let migrations = TypeqlMigrations::new(people(MANY_NICKS), dir.path());

    let again = migrations.apply(pool).await.expect("applied");

    assert!(again.is_empty(), "{again:?}");
    let ledger = TypeqlMigrator::new(pool.clone())
        .applied()
        .await
        .expect("read");
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].name(), "0001_init");
    assert_eq!(
        ledger[0].checksum(),
        migrations.files().expect("files")[0].checksum()
    );
    assert_eq!(count(pool, "$p isa person;").await, 1);
}

pub async fn an_optional_attribute_is_added_beside_the_data_stored(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let aged = people(
        const {
            &[
                key("pid"),
                owns("nick", Cardinality::MANY),
                owns("age", Cardinality::OPTIONAL),
            ]
        },
    )
    .attribute_type(AGE);
    let migrations = TypeqlMigrations::new(aged.clone(), dir.path());

    let pending = migrations.pending().expect("pending");
    assert!(
        pending.iter().all(|step| step.safety() == SafetyTier::Safe),
        "{pending:?}"
    );
    migrations.generate("age").expect("generated");
    let applied = migrations.apply(pool).await.expect("applied");

    assert_eq!(applied, ["0002_age"]);
    assert_eq!(
        live_schema(pool).await.expect("read"),
        aged.model().expect("one schema")
    );
    assert_eq!(
        count(pool, r#"$p isa person, has nick "countess";"#).await,
        1
    );
    write(
        pool,
        r#"match $p isa person, has pid "ada"; insert $p has age 36;"#,
    )
    .await;
    assert_eq!(count(pool, "$p isa person, has age 36;").await, 1);
}

pub async fn a_cardinality_the_data_breaks_fails_at_commit_and_leaves_everything_as_it_was(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let before = live_schema(pool).await.expect("read");
    let one_nick = people(const { &[key("pid"), owns("nick", Cardinality::OPTIONAL)] });
    let migrations = TypeqlMigrations::new(one_nick, dir.path());

    let pending = migrations.pending().expect("pending");
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].statement(),
        "redefine person owns nick @card(0..1);"
    );
    assert_eq!(pending[0].safety(), SafetyTier::Review);
    migrations.generate("one_nick").expect("generated");
    let failed = migrations
        .apply(pool)
        .await
        .expect_err("the data breaks it");

    assert_failed_at_the_commit_of_one_nick(&failed);
    assert_eq!(live_schema(pool).await.expect("read"), before);
    assert_eq!(applied_names(pool).await, ["0001_init"]);
    assert_eq!(count(pool, "$p isa person, has nick $n;").await, 2);
}

/// `failed` is the commit of `0002_one_nick`, refused for a cardinality.
fn assert_failed_at_the_commit_of_one_nick(failed: &TypeqlMigrationError) {
    assert!(
        matches!(
            failed,
            TypeqlMigrationError::MigrationFailed { name, step: 2, total: 1, statement, cause }
                if name == "0002_one_nick"
                    && statement == "commit"
                    && matches!(&**cause, TypeqlError::Cardinality { code, .. } if code == "CNT5")
        ),
        "{failed:?}"
    );
    assert_eq!(failed.error_code(), "TYPEQL_MIG_010");
}

pub async fn a_statement_the_data_breaks_names_its_step_and_applies_nothing_of_the_file(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    write(
        pool,
        r#"insert $p isa person, has pid "bea", has nick "ada";"#,
    )
    .await;
    let before = live_schema(pool).await.expect("read");
    let unique = people(
        const {
            &[
                key("pid"),
                Owns {
                    unique: true,
                    ..owns("nick", Cardinality::MANY)
                },
                owns("age", Cardinality::OPTIONAL),
            ]
        },
    )
    .attribute_type(AGE);
    let migrations = TypeqlMigrations::new(unique, dir.path());
    migrations.generate("unique_nick").expect("generated");

    let failed = migrations
        .apply(pool)
        .await
        .expect_err("two people share a nick");

    assert!(
        matches!(
            &failed,
            TypeqlMigrationError::MigrationFailed { step: 3, total: 3, statement, cause, .. }
                if statement == "define person owns nick @unique;"
                    && matches!(&**cause, TypeqlError::UniqueViolation { code, .. } if code == "CNT9")
        ),
        "{failed:?}"
    );
    // The two statements before it ran in the same transaction, and went with it.
    assert_eq!(live_schema(pool).await.expect("read"), before);
    assert_eq!(applied_names(pool).await, ["0001_init"]);
}

const fn played(relation: &'static str, role: &'static str) -> Plays {
    Plays { relation, role }
}

/// `people(MANY_NICKS)` with the person, its key, the relation and a role under new names.
fn renamed_people() -> TypeqlSchema {
    TypeqlSchema::new()
        .attribute_type(attribute("ident", ValueType::String))
        .attribute_type(NICK)
        .entity_type(entity(
            "human",
            const { &[key("ident"), owns("nick", Cardinality::MANY)] },
            const { &[played("job", "worker")] },
        ))
        .entity_type(entity(
            "company",
            const { &[key("ident")] },
            const { &[played("job", "employer")] },
        ))
        .relation_type(relation(
            "job",
            const {
                &[
                    role("worker", Cardinality::ONE),
                    role("employer", Cardinality::MANY),
                ]
            },
        ))
        .renamed("person", "human")
        .renamed("pid", "ident")
        .renamed("employment", "job")
        .renamed_role("job", "employee", "worker")
}

pub async fn a_renamed_type_and_role_keep_their_data(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let renamed = renamed_people();
    let migrations = TypeqlMigrations::new(renamed.clone(), dir.path());

    let statements: Vec<String> = migrations
        .pending()
        .expect("pending")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        statements,
        [
            "redefine entity person label human;",
            "redefine attribute pid label ident;",
            "redefine relation employment label job;",
            "redefine job:employee label worker;",
        ]
    );
    migrations.generate("rename").expect("generated");
    migrations.apply(pool).await.expect("applied");

    assert_eq!(
        live_schema(pool).await.expect("read"),
        renamed.model().expect("one schema")
    );
    let employed = r#"$h isa human, has ident "ada", has nick "countess";
        $e isa job, links (worker: $h, employer: $c); $c has ident "acme";"#;
    assert_eq!(count(pool, employed).await, 1);
    // The declarations stay in the registry and do nothing once the snapshot has caught up.
    migrations.check().expect("in sync");
}

pub async fn a_retired_type_is_removed_once_its_instances_are_gone(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let before = live_schema(pool).await.expect("read");
    let alone = TypeqlSchema::new()
        .attribute_type(PID)
        .entity_type(entity("person", const { &[key("pid")] }, &[]))
        .retired("nick")
        .retired("company")
        .retired("employment")
        .retired_owns("person", "nick");
    let migrations = TypeqlMigrations::new(alone.clone(), dir.path());
    assert_retires_in_order(&migrations);
    migrations.generate("retire").expect("generated");

    let refused = migrations.apply(pool).await.expect_err("instances exist");
    assert_refused_for_its_instances(&refused);
    assert_eq!(live_schema(pool).await.expect("read"), before);

    delete_what_is_retired(pool).await;
    let applied = migrations.apply(pool).await.expect("applied");

    assert_eq!(applied, ["0002_retire"]);
    assert_eq!(
        live_schema(pool).await.expect("read"),
        alone.model().expect("one schema")
    );
    assert_eq!(count(pool, r#"$p isa person, has pid "ada";"#).await, 1);
}

/// `refused` is the first step, refused by the server because instances exist.
fn assert_refused_for_its_instances(refused: &TypeqlMigrationError) {
    assert!(
        matches!(
            refused,
            TypeqlMigrationError::MigrationFailed { step: 1, cause, .. }
                if cause.server_code() == Some("SVL51")
        ),
        "{refused:?}"
    );
}

/// The retirement's steps: what plays and owns first, then the types, each with its tier.
fn assert_retires_in_order(migrations: &TypeqlMigrations) {
    let pending = migrations.pending().expect("pending");
    let statements: Vec<String> = pending
        .iter()
        .map(|step| format!("{:?}: {step}", step.safety()))
        .collect();
    assert_eq!(
        statements,
        [
            "Review: undefine plays employment:employee from person;",
            "Destructive: undefine owns nick from person;",
            "Review: undefine plays employment:employer from company;",
            "Destructive: undefine employment;",
            "Destructive: undefine company;",
            "Destructive: undefine nick;",
        ]
    );
}

/// Deletes every instance of the types the retirement removes.
async fn delete_what_is_retired(pool: &TypeqlPool) {
    write(pool, "match $e isa employment; delete $e;").await;
    write(pool, "match $c isa company; delete $c;").await;
    write(
        pool,
        "match $p isa person, has nick $n; delete has $n of $p;",
    )
    .await;
}

pub async fn an_applied_file_that_was_edited_is_refused(pool: TypeqlPool) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let file = dir.path().join("typeql/0001_init.up.tql");
    let text = std::fs::read_to_string(&file).expect("read");
    std::fs::write(&file, text.replace("@card(0..)", "@card(0..9)")).expect("edited");
    let migrations = TypeqlMigrations::new(people(MANY_NICKS), dir.path());

    let refused = migrations.apply(pool).await.expect_err("edited");

    assert!(
        matches!(&refused, TypeqlMigrationError::MigrationChanged { name, .. } if name == "0001_init"),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "TYPEQL_MIG_009");
}

pub async fn two_runners_starting_at_once_apply_each_migration_exactly_once(
    pool: TypeqlPool,
    other: TypeqlPool,
) {
    let files: Vec<MigrationFile> = (1..=6)
        .map(|number| {
            MigrationFile::new(
                format!("{number:04}_step"),
                format!("define attribute a{number}, value string;\ndefine entity e{number}, owns a{number} @card(0..1);"),
            )
            .expect("a migration")
        })
        .collect();
    let first = TypeqlMigrator::new(pool.clone());
    let second = TypeqlMigrator::new(other.clone());

    let (by_first, by_second) = tokio::join!(first.apply_all(&files), second.apply_all(&files));

    let mut ran = by_first.expect("the first runner finished");
    ran.extend(by_second.expect("the second runner finished"));
    ran.sort();
    let names: Vec<&str> = files.iter().map(MigrationFile::name).collect();
    assert_eq!(
        ran, names,
        "each migration is applied by exactly one runner"
    );
    assert_eq!(applied_names(&pool).await, names);
    assert_eq!(
        live_schema(&other).await.expect("read").labels().count(),
        12
    );
    other.close().await;
}

pub async fn the_database_drifts_from_the_models_until_their_migration_is_applied(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    people_with_data(pool, dir.path()).await;
    let aged = people(
        const {
            &[
                key("pid"),
                owns("nick", Cardinality::MANY),
                owns("age", Cardinality::OPTIONAL),
            ]
        },
    )
    .attribute_type(AGE);
    let migrations = TypeqlMigrations::new(aged, dir.path());

    let pending = migrations.check().expect_err("a model changed");
    assert!(
        matches!(pending, TypeqlMigrationError::Pending { .. }),
        "{pending:?}"
    );
    assert_eq!(migrations.drift(pool).await.expect("compared").len(), 2);

    migrations.generate("age").expect("generated");
    migrations.check().expect("the models are their migrations");
    assert_eq!(migrations.drift(pool).await.expect("compared").len(), 2);
    migrations.apply(pool).await.expect("applied");
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
}

/// Turns the live schema into `schema` by the steps the diff gives, applied as one
/// migration, and checks the database then holds exactly what the models declare.
async fn migrate_live(pool: &TypeqlPool, schema: &TypeqlSchema, name: &str) -> Vec<String> {
    let live = live_schema(pool).await.expect("read");
    let steps = schema.steps_from(&live).expect("a diff");
    let statements: Vec<String> = steps.iter().map(ToString::to_string).collect();
    let file = MigrationFile::new(name, statements.join("\n")).expect("a migration");
    TypeqlMigrator::new(pool.clone())
        .apply_all(&[file])
        .await
        .unwrap_or_else(|error| panic!("{name} failed: {error:?}\n{}", statements.join("\n")));
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema"),
        "{name}:\n{}",
        statements.join("\n")
    );
    statements
}

const fn up_to(max: u64) -> Cardinality {
    Cardinality {
        min: 0,
        max: Some(max),
    }
}

const PARENT: Role = role("parent", up_to(2));
const GUARDIAN: Role = role("guardian", up_to(1));
const CHILD: Role = role("child", Cardinality::ONE);
const WITNESS: Role = role("witness", Cardinality::OPTIONAL);

const FATHER: Role = role("father", Cardinality::OPTIONAL);

/// `fathership`, whose one role specialises `parentship`'s `parent`.
const FATHER_AS_PARENT: RelationType = RelationType {
    sub: Some("parentship"),
    ..relation(
        "fathership",
        &[Role {
            specialises: Some("parent"),
            ..FATHER
        }],
    )
};

/// `fathership`, whose one role specialises `parentship`'s `guardian`.
const FATHER_AS_GUARDIAN: RelationType = RelationType {
    sub: Some("parentship"),
    ..relation(
        "fathership",
        &[Role {
            specialises: Some("guardian"),
            ..FATHER
        }],
    )
};

const fn sub(
    label: &'static str,
    parent: &'static str,
    owns: &'static [Owns],
    plays: &'static [Plays],
) -> EntityType {
    EntityType {
        sub: Some(parent),
        ..entity(label, owns, plays)
    }
}

const AGE_TO_150: AttributeType = AttributeType {
    constraints: &[ValueConstraint::Range {
        from: Some("0"),
        to: Some("150"),
    }],
    ..AGE
};

const AGE_TO_200: AttributeType = AttributeType {
    constraints: &[ValueConstraint::Range {
        from: Some("0"),
        to: Some("200"),
    }],
    ..AGE
};

/// The types the walk through every change kind keeps the same.
fn family() -> TypeqlSchema {
    TypeqlSchema::new()
        .attribute_type(PID)
        .entity_type(EntityType {
            is_abstract: true,
            ..entity("party", const { &[key("pid")] }, &[])
        })
}

/// Everything new: supertypes, a specialised role, plain ownerships.
fn first() -> TypeqlSchema {
    const OWNED: &[Owns] = &[
        owns("nick", Cardinality::OPTIONAL),
        owns("age", Cardinality::OPTIONAL),
    ];
    family()
        .attribute_type(NICK)
        .attribute_type(AGE)
        .entity_type(sub("person", "party", OWNED, &[]))
        .entity_type(entity("student", &[], &[]))
        .relation_type(relation(
            "parentship",
            const { &[PARENT, role("guardian", up_to(2)), CHILD] },
        ))
        .relation_type(FATHER_AS_PARENT)
}

/// Annotations added, a supertype and a played role and a role added, a cardinality
/// tightened, a specialisation moved.
fn second() -> TypeqlSchema {
    const OWNED: &[Owns] = &[
        Owns {
            unique: true,
            ..owns("nick", Cardinality::OPTIONAL)
        },
        Owns {
            constraints: &[ValueConstraint::Values(&["18", "21"])],
            ..owns("age", Cardinality::ONE)
        },
    ];
    family()
        .attribute_type(AttributeType {
            independent: true,
            constraints: &[ValueConstraint::Regex(r"^\w+$")],
            ..NICK
        })
        .attribute_type(AGE_TO_150)
        .entity_type(sub(
            "person",
            "party",
            OWNED,
            const { &[played("parentship", "child")] },
        ))
        .entity_type(sub("student", "person", &[], &[]))
        .relation_type(relation(
            "parentship",
            const { &[PARENT, GUARDIAN, CHILD, WITNESS] },
        ))
        .relation_type(FATHER_AS_GUARDIAN)
}

/// Annotations changed, a unique ownership made the key, a supertype changed, a type and a
/// role made abstract.
fn third() -> TypeqlSchema {
    const OWNED: &[Owns] = &[
        key("nick"),
        Owns {
            constraints: &[ValueConstraint::Values(&["18", "21", "65"])],
            ..owns("age", Cardinality::OPTIONAL)
        },
    ];
    const ROLES: &[Role] = &[
        PARENT,
        Role {
            is_abstract: true,
            ..GUARDIAN
        },
        CHILD,
        WITNESS,
    ];
    family()
        .attribute_type(AttributeType {
            constraints: &[ValueConstraint::Regex(r"^[a-z]+$")],
            ..NICK
        })
        .attribute_type(AGE_TO_200)
        .entity_type(sub(
            "person",
            "party",
            OWNED,
            const { &[played("parentship", "child")] },
        ))
        .entity_type(EntityType {
            is_abstract: true,
            ..sub("student", "party", &[], &[])
        })
        .relation_type(relation("parentship", ROLES))
        .relation_type(FATHER_AS_GUARDIAN)
}

/// Annotations removed, the key made plain, a supertype dropped, and a played role, an
/// ownership, a role and two types retired.
fn fourth() -> TypeqlSchema {
    family()
        .attribute_type(NICK)
        .entity_type(sub(
            "person",
            "party",
            const { &[owns("nick", Cardinality::MANY)] },
            &[],
        ))
        .entity_type(entity("student", &[], &[]))
        .relation_type(relation("parentship", const { &[PARENT, GUARDIAN, CHILD] }))
        .retired("age")
        .retired("fathership")
        .retired_owns("person", "age")
        .retired_role("parentship", "witness")
}

pub async fn every_kind_of_change_is_a_statement_the_server_accepts(pool: TypeqlPool) {
    let pool = &pool;

    migrate_live(pool, &first(), "0001_first").await;
    migrate_live(pool, &second(), "0002_second").await;
    migrate_live(pool, &third(), "0003_third").await;
    let statements = migrate_live(pool, &fourth(), "0004_fourth").await;

    assert!(
        statements.contains(&"undefine @key from person owns nick;".to_owned()),
        "{statements:?}"
    );
    assert_eq!(applied_names(pool).await.len(), 4);
}

/// The models of [`derived`], once a person and an employment are deleted by marking them.
mod soft_deletable {
    use super::*;

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(soft_delete, plays(Employment::employee))]
    pub struct Person {
        #[entity(id)]
        pub id: Uuid,
        pub name: String,
        pub nickname: Option<String>,
    }

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(plays(Employment::employer))]
    pub struct Company {
        #[entity(id)]
        pub id: String,
    }

    #[derive(Relation, Debug, PartialEq)]
    #[relation(soft_delete)]
    pub struct Employment {
        #[relation(role(Person))]
        pub employee: Uuid,
        #[relation(role(Company))]
        pub employer: String,
        pub since: i64,
    }
}

/// The statements of the `index`th migration file, without its comments.
fn statements_of(migrations: &TypeqlMigrations, index: usize) -> Vec<String> {
    let files = migrations.files().expect("files");
    files[index]
        .text()
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

pub async fn declaring_a_model_soft_deletable_migrates_its_marker_in_beside_the_data_stored(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    generate_and_apply(pool, derived_models(), dir.path(), "init").await;
    let ada = derived::Person {
        id: Uuid::new_v4(),
        name: "Ada".to_owned(),
        nickname: None,
    };
    let stored = pool.repository::<derived::Person>().insert(&ada).await;
    stored.expect("stored");
    let schema = TypeqlSchema::new()
        .entity::<soft_deletable::Person>()
        .entity::<soft_deletable::Company>()
        .relation::<soft_deletable::Employment>();
    let migrations = TypeqlMigrations::new(schema.clone(), dir.path());

    let written = migrations.generate("soft_delete").expect("generated");
    assert_eq!(
        written,
        Some(dir.path().join("typeql/0002_soft_delete.up.tql"))
    );
    assert_eq!(
        statements_of(&migrations, 1),
        [
            "define attribute employment-deleted-at, value datetime-tz;",
            "define attribute person-deleted-at, value datetime-tz;",
            "define employment owns employment-deleted-at @card(0..1);",
            "define person owns person-deleted-at @card(0..1);",
        ]
    );
    let applied = migrations.apply(pool).await.expect("applied");

    assert_eq!(applied, ["0002_soft_delete"]);
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    assert_soft_deletes(pool, &ada).await;
}

/// `ada`, stored before the marker existed, is soft-deleted and still read on request.
async fn assert_soft_deletes(pool: &TypeqlPool, ada: &derived::Person) {
    let people = pool.repository::<soft_deletable::Person>();
    assert!(people.soft_delete(&ada.id).await.expect("soft-deleted"));
    assert_eq!(people.find(&ada.id).await.expect("read"), None);
    let kept = people.find_with_deleted(&ada.id).await.expect("read");
    assert_eq!(kept.map(|person| person.name), Some(ada.name.clone()));
}

mod functions {
    use fundamental_typeql::{Stream, function, typeql};

    use super::derived::{Employment, Person};

    /// Everyone employed.
    #[function]
    pub fn employed() -> Stream<Person> {
        typeql! {
            match $e isa {Employment}, links ({Employment::employee}: $p);
            return { $p };
        }
    }

    /// How many people there are.
    #[function(name = "head_count")]
    pub fn everyone_counted() -> i64 {
        typeql! { match $p isa {Person}; return count; }
    }

    /// How many people are employed: `head_count`, as it was changed to be.
    #[function(name = "head_count")]
    pub fn the_employed_counted() -> i64 {
        typeql! { match let $p in {employed}(); return count; }
    }

    /// Recurses through a negation, which no schema may hold.
    #[function]
    pub fn unstratified(person: &Person) -> Stream<Person> {
        typeql! {
            match
                $q isa {Person};
                not { let $r in {unstratified}($q); $r is $person; };
            return { $q };
        }
    }
}

/// The derived models, registered.
fn derived_models() -> TypeqlSchema {
    use derived::{Company, Employment, Person};
    TypeqlSchema::new()
        .entity::<Person>()
        .entity::<Company>()
        .relation::<Employment>()
}

/// Writes the next migration of `schema` into `dir`, applies it, and answers its text.
async fn migrate_to(pool: &TypeqlPool, schema: &TypeqlSchema, dir: &Path, name: &str) -> String {
    let migrations = TypeqlMigrations::new(schema.clone(), dir);
    let written = migrations
        .generate(name)
        .expect("generated")
        .expect("something to write");
    migrations.apply(pool).await.expect("applied");
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema"),
        "after `{name}`"
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    std::fs::read_to_string(written).expect("the migration is read")
}

/// Stores two people and employs the first, whose id it answers.
async fn two_people_one_employed(pool: &TypeqlPool) -> Uuid {
    use derived::{Company, Employment, Person};
    let (ada, bob) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [ada, bob] {
        let person = Person {
            id,
            name: "Someone".to_owned(),
            nickname: None,
        };
        pool.repository::<Person>()
            .insert(&person)
            .await
            .expect("stored");
    }
    let acme = Company {
        id: "acme".to_owned(),
    };
    pool.repository::<Company>()
        .insert(&acme)
        .await
        .expect("stored");
    let employment = Employment {
        employee: ada,
        employer: acme.id,
        since: 1843,
    };
    pool.relations::<Employment>()
        .insert(&employment)
        .await
        .expect("employed");
    ada
}

/// The first migration defines both functions in one `define`, and they answer.
async fn functions_are_added(pool: &TypeqlPool, dir: &Path) {
    use functions::{employed, everyone_counted};
    let added = derived_models()
        .function::<employed>()
        .function::<everyone_counted>();
    let text = migrate_to(pool, &added, dir, "init").await;
    assert!(
        text.contains(
            "define\n  fun employed() -> { person }: match $e isa employment, links (employee: $p); \
             return { $p };\n  fun head_count() -> integer: match $p isa person; return count;"
        ),
        "{text}"
    );
    let ada = two_people_one_employed(pool).await;
    assert_eq!(everyone_counted(pool).await.expect("called"), 2);
    let found = employed(pool).await.expect("called");
    assert_eq!(found.iter().map(|p| p.id).collect::<Vec<_>>(), [ada]);
}

/// A function gone from the models is refused until it is retired, then undefined.
async fn a_function_is_retired(pool: &TypeqlPool, dir: &Path) {
    let gone = derived_models().function::<functions::employed>();
    let refused = TypeqlMigrations::new(gone.clone(), dir)
        .generate("uncounted")
        .expect_err("the function is gone and not retired");
    assert!(
        matches!(
            &refused,
            TypeqlMigrationError::Refused { report }
                if report.contains("head_count: the function is gone")
        ),
        "{refused:?}"
    );
    let retired = gone.retired_function("head_count");
    let text = migrate_to(pool, &retired, dir, "uncounted").await;
    assert!(text.contains("undefine fun head_count;"), "{text}");
    let schema = pool.schema().await.expect("the schema");
    assert!(!schema.contains("head_count"), "{schema}");
    assert!(schema.contains("fun employed"), "{schema}");
}

pub async fn a_function_is_defined_redefined_and_undefined_by_migrations(pool: TypeqlPool) {
    use functions::{employed, the_employed_counted};
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    functions_are_added(pool, dir.path()).await;

    let changed = derived_models()
        .function::<employed>()
        .function::<the_employed_counted>();
    let text = migrate_to(pool, &changed, dir.path(), "employed_only").await;
    assert!(
        text.contains(
            "redefine fun head_count() -> integer: match let $p in employed(); return count;"
        ),
        "{text}"
    );
    assert_eq!(the_employed_counted(pool).await.expect("called"), 1);

    a_function_is_retired(pool, dir.path()).await;
    assert_eq!(applied_names(pool).await.len(), 3);
}

pub async fn a_function_that_recurses_through_a_negation_fails_the_migration_at_commit(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    migrate_to(pool, &derived_models(), dir.path(), "init").await;
    let before = live_schema(pool).await.expect("read");
    let recursive = derived_models().function::<functions::unstratified>();
    let migrations = TypeqlMigrations::new(recursive, dir.path());
    migrations.generate("unstratified").expect("generated");

    let failed = migrations
        .apply(pool)
        .await
        .expect_err("the recursion cannot be stratified");

    assert!(
        matches!(
            &failed,
            TypeqlMigrationError::MigrationFailed { name, statement, cause, .. }
                if name == "0002_unstratified"
                    && statement == "commit"
                    && matches!(&**cause, TypeqlError::FunctionRecursion { code, .. } if code == "FUN9")
        ),
        "{failed:?}"
    );
    let TypeqlMigrationError::MigrationFailed { cause, .. } = &failed else {
        unreachable!("matched above");
    };
    assert_eq!(cause.error_code(), "TYPEQL_024");
    assert_eq!(live_schema(pool).await.expect("read"), before);
    assert_eq!(applied_names(pool).await, ["0001_init"]);
}
