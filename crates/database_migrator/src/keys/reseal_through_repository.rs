//! [`ResealThroughRepository`]: a listed model that has a repository.

#[cfg(any(feature = "sql", feature = "cql"))]
use fundamental_core::model::{BoundTo, Model};
#[cfg(feature = "cql")]
use fundamental_core::model::{CqlDb, CqlModel};
#[cfg(feature = "sql")]
use fundamental_core::model::{SqlDb, SqlModel};

use super::ResealModels;
#[cfg(any(feature = "sql", feature = "cql"))]
use super::ResealProbe;

/// Registers a listed model that has a repository: it is resealed through it, when it has a
/// `Secret` column. Called by `migrate_main!`; see [`ResealProbe`](super::ResealProbe).
#[doc(hidden)]
pub trait ResealThroughRepository {
    /// Registers the model with `models`.
    fn register(&self, models: &mut ResealModels);
}

#[cfg(feature = "sql")]
impl<M> ResealThroughRepository for ResealProbe<SqlDb, M>
where
    M: BoundTo<SqlDb>
        + SqlModel
        + Model
        + fundamental_sql::FromRow
        + fundamental_sql::ToRow
        + Send
        + Sync
        + 'static,
{
    fn register(&self, models: &mut ResealModels) {
        models.sql_model::<M>();
    }
}

#[cfg(feature = "cql")]
impl<M> ResealThroughRepository for ResealProbe<CqlDb, M>
where
    M: BoundTo<CqlDb>
        + CqlModel
        + Model
        + fundamental_cql::ToRow
        + fundamental_cql::FromRow
        + Send
        + Sync
        + 'static,
{
    fn register(&self, models: &mut ResealModels) {
        models.cql_model::<M>();
    }
}
