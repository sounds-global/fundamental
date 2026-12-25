use fundamental_typeql::test_support::ReclaimedDatabase;
use fundamental_typeql::{Backend, DriverBackend, TypeqlConfig, TypeqlPool};

use crate::test_container_error::TestContainerError;
use crate::typeql::typedb_server::{DATABASE_PREFIX, TypedbServer};

/// One test's own database, on the server every suite shares.
///
/// Per test, since tests run concurrently. Hold it for the whole test: it is deleted on drop.
#[derive(Debug)]
pub struct TypeqlDatabase {
    pool: TypeqlPool,
    /// The name, and the promise to delete whatever was created under it.
    ///
    /// Claimed before the database is created. It holds the settings and not the pool, since
    /// teardown runs outside the test's runtime.
    reclaimed: ReclaimedDatabase,
}

impl TypeqlDatabase {
    /// Creates a uniquely named, empty database on `server` and connects a pool to it.
    ///
    /// # Errors
    /// Returns [`TestContainerError::Provision`] if the server is up but the database could
    /// not be created or connected to.
    pub async fn mint(server: &'static TypedbServer) -> Result<Self, TestContainerError> {
        let reclaimed =
            ReclaimedDatabase::claim(server.admin_config(), DATABASE_PREFIX).map_err(|error| {
                TestContainerError::Provision {
                    engine: "typedb",
                    fixture: "database name".to_owned(),
                    detail: error.to_string(),
                }
            })?;
        let name = reclaimed.name().to_owned();
        let provision = |detail: String| TestContainerError::Provision {
            engine: "typedb",
            fixture: format!("database {name}"),
            detail,
        };

        let admin = DriverBackend::connect(reclaimed.config())
            .await
            .map_err(|error| provision(format!("{error:?}")))?;
        let created = admin.create_database(&name).await;
        admin.close().await;
        created.map_err(|error| provision(format!("{error:?}")))?;

        let pool = TypeqlPool::connect(reclaimed.config())
            .await
            .map_err(|error| provision(format!("{error:?}")))?;
        Ok(Self { pool, reclaimed })
    }

    /// The pool for this database. Clone it to hand to the code under test.
    #[must_use]
    pub const fn pool(&self) -> &TypeqlPool {
        &self.pool
    }

    /// How this database is reached, for a test that opens a connection of its own.
    #[must_use]
    pub const fn config(&self) -> &TypeqlConfig {
        self.reclaimed.config()
    }

    /// This database's name, for diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        self.reclaimed.name()
    }
}
