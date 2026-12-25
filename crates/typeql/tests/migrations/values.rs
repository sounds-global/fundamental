//! A value a constraint names is read back from TypeDB as the model wrote it, though the
//! server prints it another way: a backslash once, a number in its one spelling.

use fundamental_core::Error as _;
use fundamental_macros::Entity;
use fundamental_typeql::migration::{TypeqlMigrations, TypeqlSchema, live_schema};
use fundamental_typeql::{TypeqlError, TypeqlPool};
use tempfile::TempDir;
use uuid::Uuid;

use super::generate_and_apply;

/// A file whose fields each take one of a few values that need escaping or respelling.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Asset {
    #[entity(id)]
    pub id: Uuid,
    /// A backslash, a quote, two backslashes before a quote, and a line break.
    #[entity(values(r"C:\temp", r#"q"t"#, r#"a\\"b"#, "two\nlines"))]
    pub path: String,
    /// Numbers TypeDB prints as `0.1` and `1000.0`.
    #[entity(values(0.10, 1e3))]
    pub ratio: Option<f64>,
    /// Bounds that hold a backslash.
    #[entity(range(min = r"a\a", max = r"a\z"))]
    pub key: Option<String>,
}

fn asset(path: &str) -> Asset {
    Asset {
        id: Uuid::new_v4(),
        path: path.to_owned(),
        ratio: Some(0.1),
        key: Some(r"a\m".to_owned()),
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

/// Every listed value is taken as it is, and one that only looks like it is refused.
async fn each_value_is_held_to_its_list(pool: &TypeqlPool) {
    let assets = pool.repository::<Asset>();
    for path in [r"C:\temp", r#"q"t"#, r#"a\\"b"#, "two\nlines"] {
        let stored = asset(path);
        assets.insert(&stored).await.expect("a listed value");
        assert_eq!(assets.find(&stored.id).await.expect("read"), Some(stored));
    }
    let thousand = Asset {
        ratio: Some(1000.0),
        ..asset(r"C:\temp")
    };
    assets.insert(&thousand).await.expect("a listed number");

    // The escapes of the listed values, taken as text, are not listed.
    for path in [r"C:\\temp", "C:\temp", r#"q\"t"#, r#"a\"b"#, r"two\nlines"] {
        let unlisted = assets.insert(&asset(path)).await;
        assert_eq!(broken(unlisted), "CNT8", "{path}");
    }
    let half = Asset {
        ratio: Some(0.5),
        ..asset(r"C:\temp")
    };
    assert_eq!(broken(assets.insert(&half).await), "CNT8");
    let outside = Asset {
        key: Some("b".to_owned()),
        ..asset(r"C:\temp")
    };
    assert_eq!(broken(assets.insert(&outside).await), "CNT7");
}

pub async fn a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_a_define(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let defined = pool.definition().entity::<Asset>().define().await;
    defined.expect("the schema is defined");

    each_value_is_held_to_its_list(pool).await;

    let schema = TypeqlSchema::new().entity::<Asset>();
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(
        schema
            .drift_from(&live_schema(pool).await.expect("read"))
            .expect("compared")
            .is_empty()
    );
}

pub async fn a_listed_value_with_a_backslash_is_read_back_as_the_model_wrote_it_after_its_migration(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let dir = TempDir::new().expect("a directory");
    let schema = TypeqlSchema::new().entity::<Asset>();
    generate_and_apply(pool, schema.clone(), dir.path(), "init").await;
    let migrations = TypeqlMigrations::new(schema.clone(), dir.path());

    // The migration is written for the parser: each backslash escaped, each number as the
    // server spells it.
    let written = migrations.files().expect("files").remove(0);
    let path = r#"define asset owns asset-path @card(1..1) @values("C:\\temp", "q\"t", "a\\\\\"b", "two\nlines");"#;
    let ratio = "define asset owns asset-ratio @card(0..1) @values(0.1, 1000.0);";
    let key = r#"define asset owns asset-key @card(0..1) @range("a\\a".."a\\z");"#;
    for statement in [path, ratio, key] {
        assert!(written.text().contains(statement), "{}", written.text());
    }
    assert_eq!(
        live_schema(pool).await.expect("read"),
        schema.model().expect("one schema")
    );
    assert!(migrations.drift(pool).await.expect("compared").is_empty());
    migrations.check().expect("the models are their migrations");

    each_value_is_held_to_its_list(pool).await;
}
