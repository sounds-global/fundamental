//! [`live_schema`]: the schema a database holds now.

use tracing::instrument;

use super::{SchemaModel, TypeqlMigrationError};
use crate::TypeqlPool;

/// The schema `pool`'s database holds, as last committed, without Fundamental's own types
/// (the migration ledger): what the application's models are compared with.
///
/// It is read through [`Backend::schema`](crate::Backend::schema) as TypeQL text and parsed
/// by the official TypeQL parser, with each value a constraint names read as the server
/// prints it ([`SchemaModel::parse_live`]).
///
/// ```no_run
/// # use fundamental_typeql::migration::{TypeqlMigrationError, TypeqlSchema, live_schema};
/// # async fn example(pool: &fundamental_typeql::TypeqlPool, schema: &TypeqlSchema) -> Result<(), TypeqlMigrationError> {
/// // Nothing to do turns the live schema into the models: they agree.
/// assert!(schema.drift_from(&live_schema(pool).await?)?.is_empty());
/// # Ok(())
/// # }
/// ```
///
/// # Errors
/// [`TypeqlMigrationError::Database`] when the database cannot be asked, and
/// [`TypeqlMigrationError::Unparsable`] when it holds what [`SchemaModel`] does not model.
#[instrument(level = "debug", skip(pool), err(level = "debug", Debug))]
pub async fn live_schema(pool: &TypeqlPool) -> Result<SchemaModel, TypeqlMigrationError> {
    let text = pool.schema().await?;
    Ok(SchemaModel::parse_live(&text)?.without_reserved())
}
