//! [`ResealUnreadable`]: a listed model that has no repository.

use fundamental_core::model::{Database, Model};
use fundamental_db::migration::{MigrationDatabase, ModelSchema};

use super::{ResealEngine, ResealModels, ResealProbe};

/// Registers a listed model that has no repository, as one declared without its row
/// conversions: with a `Secret` column it is listed as unreadable, so `stale` and `reseal`
/// report it and are not clean, and no key is retired on the word of a run that never read
/// it. Called by `migrate_main!`; see [`ResealProbe`].
#[doc(hidden)]
pub trait ResealUnreadable {
    /// Registers the model with `models`.
    fn register(&self, models: &mut ResealModels);
}

impl<D, M> ResealUnreadable for &ResealProbe<D, M>
where
    D: Database,
    M: Model + ModelSchema<D>,
{
    fn register(&self, models: &mut ResealModels) {
        let engine = match M::MIGRATION_DATABASE {
            MigrationDatabase::SqlDb => ResealEngine::Sql,
            MigrationDatabase::CqlDb => ResealEngine::Cql,
            MigrationDatabase::OfflineDb => return,
        };
        if !M::secret_columns().is_empty() {
            models.unreadable(engine, &M::table_schema().name, M::TYPE_NAME);
        }
    }
}
