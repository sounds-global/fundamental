use fundamental_config::AppSettings;
use fundamental_core::Environment;
use fundamental_secrets::VaultClient;
use fundamental_sql::{SqlConnections, SqlPool, SqlResult};
use prometheus::Registry;

use crate::AppError;
use crate::credential_source::CredentialSource;
use crate::pools::Pools;
use crate::surface::Surface;

/// What an [`App`](crate::App) is served with: its settings, its database pools and its listed pages.
///
/// The pools are the ones the app opened from its settings: the SQL ones always, and with the
/// `typeql` feature the TypeDB ones, `typeql_connections`.
#[derive(Debug, Clone)]
pub struct Served {
    settings: AppSettings,
    pools: Pools,
    listed_pages: Vec<String>,
    /// The process's metrics registry, which the admin port's `/metrics` renders.
    metrics: Registry,
    /// The app's one vault session, shared by every surface.
    vault: CredentialSource,
}

impl Served {
    /// What an app is served with, its metrics registry empty.
    #[must_use]
    pub fn new(
        settings: AppSettings,
        connections: SqlConnections,
        listed_pages: Vec<String>,
    ) -> Self {
        let vault = CredentialSource::new(&settings.config().secrets);
        let pools = Pools::of_sql(connections);
        Self::with_metrics(settings, pools, listed_pages, Registry::new(), vault)
    }

    /// The same, served with the TypeDB pools `connections` in place of the ones it held.
    ///
    /// A served app never calls it: the app opens the pools its settings declare. It is for a
    /// test of what is built from a [`Served`] (a state, a part), which hands it pools over
    /// the engine run inside the test process:
    ///
    /// ```rust
    /// # fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// use fundamental_app::Served;
    /// use fundamental_config::AppSettings;
    /// use fundamental_core::Environment;
    /// use fundamental_sql::SqlConnections;
    /// use fundamental_typeql_memory::MemoryTypedb;
    /// use std::collections::HashMap;
    ///
    /// let dir = tempfile::tempdir()?;
    /// let manifest = dir.path().join(AppSettings::MANIFEST);
    /// std::fs::write(&manifest, "[apps.www]\n")?;
    /// let settings = AppSettings::load_in("www", &manifest, Environment::Development)?;
    ///
    /// let served = Served::new(settings, SqlConnections::new(None, HashMap::new()), Vec::new())
    ///     .with_typeql(MemoryTypedb::connections(["graph"])?);
    ///
    /// assert!(served.typeql_pool("default").is_ok());
    /// assert!(served.typeql_pool("graph").is_ok());
    /// # Ok(())
    /// # }
    /// # run()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[cfg(feature = "typeql")]
    #[cfg_attr(docsrs, doc(cfg(feature = "typeql")))]
    #[must_use]
    pub fn with_typeql(mut self, connections: fundamental_typeql::TypeqlConnections) -> Self {
        self.pools.typeql = connections;
        self
    }

    /// What an app is served with, its metrics registered in `metrics` and its vault session
    /// the one `vault` holds.
    pub(crate) fn with_metrics(
        settings: AppSettings,
        pools: Pools,
        listed_pages: Vec<String>,
        metrics: Registry,
        vault: CredentialSource,
    ) -> Self {
        Self {
            settings,
            pools,
            listed_pages,
            metrics,
            vault,
        }
    }

    /// The app's shared vault client, logged in on the first surface that asks for it: a pool
    /// that leases its credential, the worker, the sync server's CQL store or the app's state.
    ///
    /// Every surface takes the same client, so the app holds one vault session. It is `None`
    /// when `[vault]` is disabled.
    ///
    /// ```rust
    /// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// use fundamental_app::Served;
    /// use fundamental_config::AppSettings;
    /// use fundamental_core::Environment;
    /// use fundamental_sql::SqlConnections;
    /// use std::collections::HashMap;
    ///
    /// let dir = tempfile::tempdir()?;
    /// let manifest = dir.path().join(AppSettings::MANIFEST);
    /// std::fs::write(&manifest, "[apps.www]\n")?;
    /// let settings = AppSettings::load_in("www", &manifest, Environment::Development)?;
    /// let served = Served::new(
    ///     settings,
    ///     SqlConnections::new(None, HashMap::new()),
    ///     Vec::new(),
    /// );
    /// // `[vault]` is disabled, so there is no client and no login.
    /// assert!(served.vault().await?.is_none());
    /// # Ok(())
    /// # }
    /// # tokio::runtime::Runtime::new()?.block_on(run())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// [`AppError::CredentialSourceUnreachable`] (`SERVE_011`) when the vault cannot be reached
    /// or refuses the app's login.
    pub async fn vault(&self) -> Result<Option<VaultClient>, AppError> {
        self.vault.client(Surface::State).await
    }

    /// The app's vault session, for the surfaces that take their credential from it.
    #[cfg(any(feature = "worker", all(feature = "sync", feature = "cql")))]
    pub(crate) fn credential_source(&self) -> &CredentialSource {
        &self.vault
    }

    /// The process's metrics registry; a clone shares it.
    pub(crate) fn metrics(&self) -> &Registry {
        &self.metrics
    }

    /// The app's settings, as loaded for this process.
    #[must_use]
    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// The environment the app runs in.
    #[must_use]
    pub fn environment(&self) -> Environment {
        self.settings.environment()
    }

    /// Every SQL pool the app declares.
    #[must_use]
    pub fn connections(&self) -> &SqlConnections {
        &self.pools.sql
    }

    /// The pool for `domain`; `"default"` is the app's `[database.sql]`.
    ///
    /// # Errors
    /// [`SqlError::Config`](fundamental_sql::SqlError::Config) when the app declares no pool
    /// for `domain`.
    pub fn pool(&self, domain: &str) -> SqlResult<SqlPool> {
        self.pools.sql.pool_for_domain(domain)
    }

    /// Every TypeDB pool the app declares, opened when the app started to serve.
    ///
    /// A model is routed by its domain:
    /// [`repository`](fundamental_typeql::TypeqlConnections::repository) and
    /// [`relations`](fundamental_typeql::TypeqlConnections::relations) give the repository of
    /// an entity or a relation on the pool its `DOMAIN` names. A clone shares the pools, so a
    /// state keeps one. The app attaches no key manager, as it attaches none to its SQL
    /// pools: a state whose models hold encrypted fields keeps
    /// `served.typeql_connections().clone().with_key_manager(keys)`.
    #[cfg(feature = "typeql")]
    #[cfg_attr(docsrs, doc(cfg(feature = "typeql")))]
    #[must_use]
    pub fn typeql_connections(&self) -> &fundamental_typeql::TypeqlConnections {
        &self.pools.typeql
    }

    /// The TypeDB pool for `domain`; `"default"` is the app's `[database.typeql]`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`](fundamental_typeql::TypeqlError::Config) when the app declares
    /// no TypeDB pool for `domain`.
    #[cfg(feature = "typeql")]
    #[cfg_attr(docsrs, doc(cfg(feature = "typeql")))]
    pub fn typeql_pool(
        &self,
        domain: &str,
    ) -> fundamental_typeql::TypeqlResult<fundamental_typeql::TypeqlPool> {
        self.pools.typeql.pool_for_domain(domain)
    }

    /// The app's own pages a search engine may list, at their canonical paths.
    #[must_use]
    pub fn listed_pages(&self) -> &[String] {
        &self.listed_pages
    }
}
