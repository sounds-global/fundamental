//! [`ReclaimedDatabase`]: a per-test database name that owns its own reclamation.

use fundamental_db::ephemeral::{EphemeralName, EphemeralNameError};

use super::drop_test_database;
use crate::TypeqlConfig;

/// The longest a test database's name may be here.
///
/// A bound the minting grammar needs, not a server limit.
const MAX_DATABASE_NAME: usize = 48;

/// A minted database name whose reclamation is already guaranteed when it is handed out.
///
/// Minted before the database is created, so a failure or a panic between the create and the
/// test's end still deletes it.
///
/// ```no_run
/// # use fundamental_typeql::{DriverBackend, TypeqlConfig, TypeqlPool};
/// # use fundamental_typeql::test_support::ReclaimedDatabase;
/// # async fn provision(node: TypeqlConfig) -> Result<(), Box<dyn std::error::Error>> {
/// // Nothing exists on the server yet, and the name is already accounted for.
/// let reclaimed = ReclaimedDatabase::claim(node, "t_")?;
///
/// let backend = DriverBackend::connect(reclaimed.config()).await?;
/// backend.create_database(reclaimed.name()).await?;
/// let pool = TypeqlPool::from_backend(backend);
/// # let _ = pool;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct ReclaimedDatabase {
    /// How the create and the teardown both connect: the settings, never a live pool, with
    /// the minted name as their database.
    config: TypeqlConfig,
}

impl ReclaimedDatabase {
    /// Mints a name and takes ownership of deleting whatever is created under it.
    ///
    /// `node` says how to reach the server; its database is replaced by the minted name.
    /// `prefix` includes its trailing separator.
    ///
    /// # Errors
    /// [`EphemeralNameError`] if the prefix is not a plain identifier, does not end with `_`,
    /// or would mint a name longer than this fixture allows.
    pub fn claim(node: TypeqlConfig, prefix: &str) -> Result<Self, EphemeralNameError> {
        let name = EphemeralName::mint(prefix, MAX_DATABASE_NAME)?;
        Ok(Self {
            config: node.database(name.as_str()),
        })
    }

    /// The database's name, for the call that is about to create it.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.config.database
    }

    /// The connection to the minted database, which the create and the teardown both use.
    #[must_use]
    pub const fn config(&self) -> &TypeqlConfig {
        &self.config
    }
}

impl Drop for ReclaimedDatabase {
    fn drop(&mut self) {
        drop_test_database(&self.config, &self.config.database);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_that_would_not_be_sweepable_is_refused_before_anything_is_created() {
        // Refused, so no value exists to drop and no teardown dials a server.
        let node = TypeqlConfig::development("127.0.0.1:1", "unused");
        let error = ReclaimedDatabase::claim(node, "t").expect_err("no separator");
        assert!(matches!(
            error,
            EphemeralNameError::PrefixNotSeparated { .. }
        ));
    }

    #[test]
    fn a_prefix_too_long_for_a_name_is_refused() {
        let node = TypeqlConfig::development("127.0.0.1:1", "unused");
        let error =
            ReclaimedDatabase::claim(node, "a_very_long_application_test_").expect_err("too long");
        assert!(matches!(error, EphemeralNameError::TooLong { .. }));
    }
}
