//! A `regex` reaches TypeDB as the model writes it: each backslash once, so `\d` is a digit to
//! the server too, after a `define` and after a generated migration alike.

use fundamental_core::Error as _;
use fundamental_macros::Entity;
use fundamental_typeql::migration::{
    MigrationFile, SafetyTier, SchemaModel, TypeqlMigrations, TypeqlMigrator, TypeqlSchema,
    live_schema,
};
use fundamental_typeql::{TypeqlError, TypeqlPool};
use tempfile::TempDir;
use uuid::Uuid;

use super::{generate_and_apply, migrate_live};

/// A part whose fields are each held to a pattern or a list that needs escaping.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Part {
    #[entity(id)]
    pub id: Uuid,
    /// Classes and counts.
    #[entity(regex = r"^\d{3}-\d{2}$")]
    pub code: String,
    /// A dot and a bracket, each meant as itself.
    #[entity(regex = r"^\w+\.\[\d\]$")]
    pub slot: Option<String>,
    /// A double quote, which the pattern writes bare.
    #[entity(regex = r#"^"\w+"$"#)]
    pub label: Option<String>,
    /// Two backslashes, each escaped in the pattern.
    #[entity(regex = r"^\\\\\w+$")]
    pub share: Option<String>,
    /// String literals, which TypeDB reads as it reads any string: a quote is escaped.
    #[entity(values("plain", "q\"t"))]
    pub kind: Option<String>,
}

/// The same part with one constrained field: what an older schema holds for it is written
/// out by hand.
mod coded {
    use super::*;

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(name = "part")]
    pub struct Part {
        #[entity(id)]
        pub id: Uuid,
        #[entity(regex = r"^\d{3}-\d{2}$")]
        pub code: String,
    }
}

fn part() -> Part {
    Part {
        id: Uuid::new_v4(),
        code: "123-45".to_owned(),
        slot: Some("bay.[3]".to_owned()),
        label: Some(r#""left""#.to_owned()),
        share: Some(r"\\depot".to_owned()),
        kind: Some("plain".to_owned()),
    }
}

/// The server's code for the constraint `stored` broke, once it is the caller's error.
fn broken<T: std::fmt::Debug>(stored: Result<T, TypeqlError>) -> String {
    let refused = stored.expect_err("the value breaks its constraint");
    assert_eq!(refused.error_code(), "TYPEQL_003", "{refused:?}");
    match refused {
        TypeqlError::ValueConstraint { code, .. } => code,
        other => panic!("not a constraint: {other:?}"),
    }
}

/// Every constraint of [`Part`] lets through what it means to, and nothing else.
async fn each_constraint_holds(pool: &TypeqlPool) {
    let parts = pool.repository::<Part>();
    let good = part();
    parts.insert(&good).await.expect("every value fits");
    let quoted = Part {
        id: Uuid::new_v4(),
        kind: Some(r#"q"t"#.to_owned()),
        ..part()
    };
    parts.insert(&quoted).await.expect("the other listed value");
    assert_eq!(parts.find(&good.id).await.expect("read"), Some(good));

    let letters = Part {
        code: "abc".to_owned(),
        ..part()
    };
    // A dot that is escaped is a dot, and not any character.
    let no_dot = Part {
        slot: Some("bayx[3]".to_owned()),
        ..part()
    };
    let unquoted = Part {
        label: Some("left".to_owned()),
        ..part()
    };
    let one_backslash = Part {
        share: Some(r"\depot".to_owned()),
        ..part()
    };
    for unfit in [letters, no_dot, unquoted, one_backslash] {
        assert_eq!(broken(parts.insert(&unfit).await), "CNT6", "{unfit:?}");
    }
    let unlisted = Part {
        kind: Some(r#"q\"t"#.to_owned()),
        ..part()
    };
    assert_eq!(broken(parts.insert(&unlisted).await), "CNT8");

    // A regex in a query is a string literal like any other, and is escaped as one.
    let found = parts.query().filter(|p| p.code.like(r"^\d{3}-4"));
    assert_eq!(found.all().await.expect("matched").len(), 2);
}

pub async fn a_regex_with_backslashes_constrains_what_is_written_after_a_define(pool: TypeqlPool) {
    let pool = &pool;
    let defined = pool.definition().entity::<Part>().define().await;
    defined.expect("the schema is defined");

    each_constraint_holds(pool).await;

    let schema = TypeqlSchema::new().entity::<Part>();
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
}

pub async fn a_regex_with_backslashes_constrains_what_is_written_after_its_migration(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let schema = TypeqlSchema::new().entity::<Part>();
    generate_and_apply(pool, schema.clone(), dir.path(), "init").await;
    let migrations = TypeqlMigrations::new(schema.clone(), dir.path());

    let written = migrations.files().expect("files").remove(0);
    let code = r#"define part owns part-code @card(1..1) @regex("^\d{3}-\d{2}$");"#;
    assert!(written.text().contains(code), "{}", written.text());
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    migrations.check().expect("the models are their migrations");

    each_constraint_holds(pool).await;
}

pub async fn a_regex_stored_with_its_backslashes_doubled_is_redefined_as_the_model_means_it(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let schema = TypeqlSchema::new().entity::<coded::Part>();
    // What was generated before a backslash was written once: each one doubled, which the
    // server reads as a backslash to match.
    let steps = schema.steps_from(&SchemaModel::default()).expect("steps");
    let statements: Vec<String> = steps.iter().map(ToString::to_string).collect();
    let doubled = statements.join("\n").replace('\\', r"\\");
    let before = MigrationFile::new("0001_init", doubled).expect("a migration");
    let migrator = TypeqlMigrator::new(pool.clone());
    migrator.apply_all(&[before]).await.expect("applied");
    let parts = pool.repository::<coded::Part>();
    let fits = coded::Part {
        id: Uuid::new_v4(),
        code: "123-45".to_owned(),
    };
    assert_eq!(broken(parts.insert(&fits).await), "CNT6");

    let migrations = TypeqlMigrations::new(schema.clone(), "unused");
    let drift = migrations.drift(pool).await.expect("compared");
    let redefine = r#"redefine part owns part-code @regex("^\d{3}-\d{2}$");"#;
    let shown: Vec<_> = drift.iter().map(|s| (s.statement(), s.safety())).collect();
    assert_eq!(shown, [(redefine, SafetyTier::Review)]);
    assert_eq!(migrate_live(pool, &schema, "0002_regex").await, [redefine]);

    parts.insert(&fits).await.expect("a code fits its pattern");
    let letters = coded::Part {
        id: Uuid::new_v4(),
        code: "abc".to_owned(),
    };
    assert_eq!(broken(parts.insert(&letters).await), "CNT6");
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
}
