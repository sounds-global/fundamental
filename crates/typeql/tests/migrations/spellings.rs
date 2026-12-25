//! Every spelling of a constraint's value is compared as the server spells it: each row of
//! the table is defined as the developer wrote it, and the schema the database answers is the
//! model's, with nothing to migrate.

use fundamental_core::model::typeql::{AttributeType, ValueConstraint, ValueType};
use fundamental_typeql::TypeqlPool;
use fundamental_typeql::migration::{
    MigrationFile, TypeqlMigrationError, TypeqlMigrator, TypeqlSchema, live_schema,
};

use super::migrate_live;
use super::spelling_table::{REFUSED, SPELLINGS};

/// A value kept for the life of the test binary: a declared type borrows its parts for good.
fn kept<T: ?Sized>(owned: Box<T>) -> &'static T {
    Box::leak(owned)
}

/// The attribute type `label` of `value`, whose only values are the one `literal` names.
fn listing(label: String, value: ValueType, literal: &'static str) -> AttributeType {
    let values: &'static [&'static str] = kept(Box::new([literal]));
    AttributeType {
        label: kept(label.into_boxed_str()),
        sub: None,
        is_abstract: false,
        value,
        constraints: kept(Box::new([ValueConstraint::Values(values)])),
        independent: false,
    }
}

/// One attribute type for each row of the table, listing the row's literal as it is sent.
fn declared() -> Vec<AttributeType> {
    SPELLINGS
        .iter()
        .enumerate()
        .map(|(row, (value, sent, _))| listing(format!("spelled-{row}"), *value, sent))
        .collect()
}

fn schema_of(types: &[AttributeType]) -> TypeqlSchema {
    types.iter().fold(TypeqlSchema::new(), |schema, declared| {
        schema.attribute_type(*declared)
    })
}

/// Checks the database answers each row as the table says the server prints it, and that
/// what it answers is the model.
async fn the_database_holds_the_table(pool: &TypeqlPool, schema: &TypeqlSchema) {
    let answered = pool.schema().await.expect("the schema");
    for (row, (value, sent, printed)) in SPELLINGS.iter().enumerate() {
        let line = format!("attribute spelled-{row},\n value {value} @values({printed});");
        assert!(
            answered.contains(&line),
            "`{sent}` is not printed `{printed}`:\n{answered}"
        );
    }
    let live = live_schema(pool).await.expect("read");
    assert_eq!(live, schema.model().expect("one schema"));
    assert!(schema.drift_from(&live).expect("compared").is_empty());
}

pub async fn every_spelling_of_a_value_is_read_back_as_the_model_after_a_define(pool: TypeqlPool) {
    let pool = &pool;
    let types = declared();
    defined(pool, &types)
        .await
        .unwrap_or_else(|error| panic!("the table was refused: {error:?}"));

    the_database_holds_the_table(pool, &schema_of(&types)).await;
}

pub async fn every_spelling_of_a_value_is_read_back_as_the_model_after_its_migration(
    pool: TypeqlPool,
) {
    let pool = &pool;
    let schema = schema_of(&declared());
    // The generated statements carry the server's spelling of each value.
    let statements = migrate_live(pool, &schema, "0001_spellings").await;
    assert_eq!(statements.len(), SPELLINGS.len());

    the_database_holds_the_table(pool, &schema).await;
}

pub async fn a_literal_the_server_refuses_is_refused_where_it_is_defined(pool: TypeqlPool) {
    let pool = &pool;
    for (row, (value, sent)) in REFUSED.iter().enumerate() {
        let declared = listing(format!("refused-{row}"), *value, sent);
        let refused = defined(pool, &[declared]).await;
        assert!(refused.is_err(), "`{sent}` was defined");
    }
    assert!(live_schema(pool).await.expect("read").is_empty());
}

/// Defines each of `types` as a model's own `define` writes it: in the developer's spelling.
async fn defined(pool: &TypeqlPool, types: &[AttributeType]) -> Result<(), TypeqlMigrationError> {
    let statements: Vec<String> = types
        .iter()
        .map(|declared| format!("define {declared}"))
        .collect();
    let file = MigrationFile::new("0001_by_hand", statements.join("\n")).expect("a migration");
    let applied = TypeqlMigrator::new(pool.clone()).apply_all(&[file]).await;
    applied.map(|_| ())
}
