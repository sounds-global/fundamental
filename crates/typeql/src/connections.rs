//! [`TypeqlConnections`]: several TypeDB databases, routed by a model's `DOMAIN`.

use std::collections::HashMap;
use std::sync::Arc;

use fundamental_config::settings::{CredentialSource, DatabaseSettings, TypeqlSettings};
use fundamental_core::Environment;
use fundamental_core::Error as _;
use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::{Connection, TypeqlEntity, TypeqlRelation};
use fundamental_db::{DatabaseMetrics, DatabaseResult, HealthCheck};
#[cfg(feature = "encryption")]
use fundamental_encryption::SharedKeyManager;
use fundamental_secrets::{LeasedCredential, RenewerHandle, VaultClient, spawn_db_lease_renewer};
use tracing::{info, warn};

use crate::sealer::Sealer;
use crate::unconnected_backend::UnconnectedBackend;
use crate::{
    Backend as _, DriverBackend, TypeqlConfig, TypeqlError, TypeqlPool, TypeqlRelationRepository,
    TypeqlRepository, TypeqlResult,
};

/// The default domain: a model that names no domain routes here.
const DEFAULT_DOMAIN: &str = "default";

/// A registry of TypeDB pools keyed by domain.
///
/// A model's `DOMAIN` selects its pool; the unnamed pool serves `"default"`. In configuration
/// the unnamed pool is `[database.typeql]` and each named one `[database.typeql.<domain>]`:
///
/// ```toml
/// [database.typeql]
/// address = "typedb.internal:1729"
/// database = "library"
/// tls = "enabled"
/// username = "app"
/// password = "${secret:typedb/app}"
///
/// [database.typeql.graph]
/// address = "typedb.internal:1729"
/// database = "graph"
/// tls = "enabled"
/// transaction_timeout_secs = 60
/// slow_query_threshold_ms = 250
///
/// [database.typeql.graph.credentials]
/// source = "vault_dynamic"
/// mount = "database"
/// role = "app-typeql"
/// ```
///
/// ```no_run
/// use fundamental_config::FundamentalConfig;
/// use fundamental_core::Environment;
/// use fundamental_macros::Entity;
/// use fundamental_typeql::TypeqlConnections;
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let config = FundamentalConfig::new(Environment::Development);
/// let vault = fundamental_secrets::VaultClient::from_settings(&config.secrets).await?;
/// let connections =
///     TypeqlConnections::from_settings(&config.database, config.environment, vault.as_ref())
///         .await?;
///
/// let people = connections.repository::<Person>()?;
/// # let _ = people;
/// # Ok(())
/// # }
/// ```
///
/// A pool on a leased credential is reconnected when the lease rotates, under every handle
/// already taken out of the registry: a repository held since start-up serves on the new
/// credential, and a transaction open at that moment finishes on the old one. The pool keeps
/// its lease renewed itself, so it goes on being rotated after the registry it was taken out
/// of is dropped, for as long as the pool is held.
#[derive(Clone)]
pub struct TypeqlConnections {
    default: Option<TypeqlPool>,
    named: HashMap<String, TypeqlPool>,
    /// The collector every pool taken out of this registry records through.
    metrics: Option<Arc<dyn DatabaseMetrics>>,
    /// Lease-renewal tasks, each shared with the pool it renews for: one is aborted when this
    /// registry's last clone and its pool's last clone are both dropped.
    renewers: Arc<Vec<Arc<RenewerHandle>>>,
    /// The key manager every pool taken out of this registry seals with, unless it has its own.
    sealer: Sealer,
}

impl TypeqlConnections {
    /// Builds the registry from configuration, connecting every declared instance.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] when an instance leases its credentials
    /// ([`CredentialSource::VaultDynamic`]) and `vault` is `None`, or its database does not
    /// exist; [`TypeqlError::CredentialUnleased`] when the vault cannot be reached or refuses
    /// the lease; [`TypeqlError::Connection`] when a server does not answer. The leases
    /// already taken are revoked.
    pub async fn from_settings(
        settings: &DatabaseSettings,
        environment: Environment,
        vault: Option<&VaultClient>,
    ) -> TypeqlResult<Self> {
        let mut renewers = Vec::new();
        let mut pools = Vec::new();
        let named = settings.named.iter().flat_map(|named| &named.typeql);
        let declared = settings
            .typeql
            .iter()
            .map(|default| (None, default))
            .chain(named.map(|(domain, pool)| (Some(domain), pool)));
        for (domain, instance) in declared {
            match connect_pool(instance, environment, vault, &mut renewers).await {
                Ok(pool) => pools.push((domain, pool)),
                Err(error) => return Err(abandon(renewers, error).await),
            }
        }

        let mut registry = Self::new(None, HashMap::new());
        registry.renewers = Arc::new(renewers);
        for (domain, pool) in pools {
            match domain {
                Some(domain) => drop(registry.named.insert(domain.clone(), pool)),
                None => registry.default = Some(pool),
            }
        }
        Ok(registry)
    }

    /// The registry [`from_settings`](Self::from_settings) would build, every setting checked
    /// and nothing connected, so a deploy refuses a bad release before restarting.
    ///
    /// Each pool it holds never connects, now or later: it answers every transaction, health
    /// check and schema read with [`TypeqlError::Unconnected`] (`TYPEQL_034`), which says the
    /// pool only checks configuration. It is there to be handed out, not used. This differs
    /// from `SqlConnections::unconnected`, whose pools are lazy and connect on first use: a
    /// TypeDB pool is one connection that is opened when the pool is, so there is no lazy one,
    /// and a check that reached a server through it would not be a check.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the instance and what is refused: credentials that are
    /// missing, an address or a CA certificate that cannot be read, or an instance that leases
    /// its credentials from Vault, which only connecting asks for.
    pub fn unconnected(
        settings: &DatabaseSettings,
        environment: Environment,
    ) -> TypeqlResult<Self> {
        let mut registry = Self::new(None, HashMap::new());
        if let Some(instance) = &settings.typeql {
            registry.default = Some(unconnected_pool(DEFAULT_DOMAIN, instance, environment)?);
        }
        for (domain, instance) in settings.named.iter().flat_map(|named| &named.typeql) {
            let pool = unconnected_pool(domain, instance, environment)?;
            registry.named.insert(domain.clone(), pool);
        }
        Ok(registry)
    }

    /// A registry of pools that are already built: for a test, which can give each domain a
    /// pool over a backend of its own with [`TypeqlPool::from_backend`], and for a caller
    /// that connects its pools itself.
    #[must_use]
    pub fn new(default: Option<TypeqlPool>, named: HashMap<String, TypeqlPool>) -> Self {
        Self {
            default,
            named,
            metrics: None,
            renewers: Arc::new(Vec::new()),
            sealer: Sealer::default(),
        }
    }

    /// Attaches the key manager every pool taken out of this registry seals and opens its
    /// models' encrypted fields with. A pool given one of its own keeps it.
    #[cfg(feature = "encryption")]
    #[must_use]
    pub fn with_key_manager(mut self, key_manager: SharedKeyManager) -> Self {
        self.sealer = Sealer::with(key_manager);
        self
    }

    /// The attached key manager, if any.
    #[cfg(feature = "encryption")]
    #[must_use]
    pub const fn key_manager(&self) -> Option<&SharedKeyManager> {
        self.sealer.keys()
    }

    /// Registers a pool for a typed [`Connection`], keyed by its `NAME`.
    ///
    /// [`Primary`](fundamental_core::model::Primary) fills the `"default"` domain.
    #[must_use]
    pub fn provide<C: Connection>(mut self, pool: TypeqlPool) -> Self {
        self.named.insert(C::NAME.to_owned(), pool);
        self
    }

    /// Attaches the collector every pool taken out of this registry records through.
    #[must_use]
    pub fn with_metrics(mut self, metrics: Arc<dyn DatabaseMetrics>) -> Self {
        self.metrics = Some(metrics);
        self
    }

    /// The attached metrics collector, if any.
    #[must_use]
    pub const fn metrics(&self) -> Option<&Arc<dyn DatabaseMetrics>> {
        self.metrics.as_ref()
    }

    /// The pool the entity `E` routes to, by its `DOMAIN`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the domain no connection is configured for.
    pub fn pool_for<E: TypeqlEntity>(&self) -> TypeqlResult<TypeqlPool> {
        self.pool_for_domain(E::DOMAIN)
    }

    /// The pool the relation `R` routes to, by its `DOMAIN`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the domain no connection is configured for.
    pub fn pool_for_relation<R: TypeqlRelation>(&self) -> TypeqlResult<TypeqlPool> {
        self.pool_for_domain(R::DOMAIN)
    }

    /// The pool of the typed [`Connection`] `C`, by its `NAME`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the connection that is not configured.
    pub fn pool_of<C: Connection>(&self) -> TypeqlResult<TypeqlPool> {
        self.pool_for_domain(C::NAME)
    }

    /// The pool of `domain`. The unnamed pool serves `"default"` unless a pool was named so.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the domain no connection is configured for.
    pub fn pool_for_domain(&self, domain: &str) -> TypeqlResult<TypeqlPool> {
        let unnamed = self.default.as_ref().filter(|_| domain == DEFAULT_DOMAIN);
        let Some(pool) = self.named.get(domain).or(unnamed) else {
            return Err(TypeqlError::Config {
                reason: format!("no TypeDB connection configured for domain '{domain}'"),
            });
        };
        Ok(self.observed(pool.clone()))
    }

    /// A repository of the entity `E`, on the pool of its `DOMAIN`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the domain no connection is configured for.
    pub fn repository<E>(&self) -> TypeqlResult<TypeqlRepository<'static, E>>
    where
        E: TypeqlEntity,
        E::Id: OwnedField,
    {
        Ok(self.pool_for::<E>()?.repository::<E>())
    }

    /// A repository of the relation `R`, on the pool of its `DOMAIN`.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] naming the domain no connection is configured for.
    pub fn relations<R: TypeqlRelation>(
        &self,
    ) -> TypeqlResult<TypeqlRelationRepository<'static, R>> {
        Ok(self.pool_for_relation::<R>()?.relations::<R>())
    }

    /// Every pool in this registry, by its domain and in the domains' order; no I/O.
    #[must_use]
    pub fn instances(&self) -> Vec<(String, TypeqlPool)> {
        let unnamed = self
            .default
            .iter()
            .filter(|_| !self.named.contains_key(DEFAULT_DOMAIN))
            .map(|pool| (DEFAULT_DOMAIN.to_owned(), pool));
        let mut instances: Vec<(String, TypeqlPool)> = self
            .named
            .iter()
            .map(|(domain, pool)| (domain.clone(), pool))
            .chain(unnamed)
            .map(|(domain, pool)| (domain, self.observed(pool.clone())))
            .collect();
        instances.sort_by(|left, right| left.0.cmp(&right.0));
        instances
    }

    /// Asks every database whether it answers, and reports each by its domain.
    ///
    /// For a readiness probe that names the connection that is down. The whole registry as
    /// one answer is its [`HealthCheck`].
    pub async fn health(&self) -> Vec<(String, DatabaseResult<()>)> {
        let mut report = Vec::new();
        for (domain, pool) in self.instances() {
            let answer = pool.health_check().await;
            if let Err(error) = &answer {
                warn!(
                    domain = %domain,
                    code = error.error_code(),
                    "a TypeDB connection failed its health check"
                );
            }
            report.push((domain, answer));
        }
        report
    }

    /// Closes every pool, then revokes each leased credential they ran on.
    ///
    /// For a graceful shutdown; a registry that is only dropped leaves each lease valid until
    /// its TTL.
    pub async fn close(&self) {
        for (domain, pool) in self.instances() {
            pool.close().await;
            info!(domain = %domain, "typeql pool closed");
        }
        for renewer in self.renewers.iter() {
            renewer.shutdown().await;
        }
    }

    /// `pool` with this registry's collector attached.
    fn observed(&self, pool: TypeqlPool) -> TypeqlPool {
        let pool = pool.sealing(&self.sealer);
        match &self.metrics {
            Some(metrics) => pool.with_metrics(Arc::clone(metrics)),
            None => pool,
        }
    }
}

impl std::fmt::Debug for TypeqlConnections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut named: Vec<_> = self.named.keys().collect();
        named.sort();
        f.debug_struct("TypeqlConnections")
            .field("default", &self.default.is_some())
            .field("named", &named)
            .field("has_metrics", &self.metrics.is_some())
            .field("renewers", &self.renewers.len())
            .finish()
    }
}

/// Reachable when every database answers; the first that does not is the error.
impl HealthCheck for TypeqlConnections {
    async fn health_check(&self) -> DatabaseResult<()> {
        self.health()
            .await
            .into_iter()
            .try_for_each(|(_, answer)| answer)
    }
}

/// Connects one instance, registering a lease renewer in `renewers` when it leases its
/// credentials.
async fn connect_pool(
    settings: &TypeqlSettings,
    environment: Environment,
    vault: Option<&VaultClient>,
    renewers: &mut Vec<Arc<RenewerHandle>>,
) -> TypeqlResult<TypeqlPool> {
    let config = TypeqlConfig::from_settings(settings, environment);
    let CredentialSource::VaultDynamic { mount, role } = &settings.credentials else {
        return TypeqlPool::connect(&config).await;
    };
    let vault = vault.ok_or_else(|| TypeqlError::Config {
        reason: format!(
            "a typeql instance requires Vault dynamic credentials (mount='{mount}', \
             role='{role}') but no vault client was provided"
        ),
    })?;
    let minted = vault.dynamic_db_creds(mount, role).await;
    let credential = minted.map_err(|source| TypeqlError::CredentialUnleased { source })?;
    let backend = match connect_leased(&config, &credential).await {
        Ok(backend) => backend,
        Err(error) => {
            let why = "the credential no connection could be opened with";
            credential.revoke(vault, why).await;
            return Err(error);
        }
    };

    let rotating = backend.clone();
    let lease = (mount.clone(), role.clone());
    let rebuild = move |fresh: LeasedCredential| {
        let backend = rotating.clone();
        let (mount, role) = lease.clone();
        async move {
            // Into the connection every handle already holds. The renewer revokes the
            // replaced credential once this returns, and the rotation drains it first.
            backend
                .rotate_credentials(&fresh.username, &fresh.password)
                .await?;
            log_connection_rotated(&mount, &role);
            Ok::<(), TypeqlError>(())
        }
    };
    let renewer = Arc::new(spawn_db_lease_renewer(
        vault.clone(),
        mount.clone(),
        role.clone(),
        credential,
        rebuild,
    ));
    renewers.push(Arc::clone(&renewer));
    // The pool keeps its renewal too, so one taken out of a registry that is then dropped is
    // still rotated.
    Ok(TypeqlPool::from_backend(backend)
        .configured(&config)
        .leased(renewer))
}

/// The pool of the instance `domain` as it would open, checked and never connected.
fn unconnected_pool(
    domain: &str,
    settings: &TypeqlSettings,
    environment: Environment,
) -> TypeqlResult<TypeqlPool> {
    let refused = |reason: String| TypeqlError::Config {
        reason: format!("the `{domain}` connection: {reason}"),
    };
    if let CredentialSource::VaultDynamic { mount, role } = &settings.credentials {
        return Err(refused(format!(
            "its credential is leased from Vault (mount='{mount}', role='{role}'), which only \
             connecting asks for"
        )));
    }
    let config = TypeqlConfig::from_settings(settings, environment);
    DriverBackend::check(&config).map_err(|error| match error {
        TypeqlError::Config { reason } => refused(reason),
        other => refused(other.to_string()),
    })?;
    Ok(TypeqlPool::from_backend(UnconnectedBackend::new(&config.database)).configured(&config))
}

/// A backend connected as `credential`, whose database answered.
async fn connect_leased(
    config: &TypeqlConfig,
    credential: &LeasedCredential,
) -> TypeqlResult<DriverBackend> {
    let mut config = config.clone();
    config.username = Some(credential.username.clone());
    config.password = Some(credential.password.clone());
    let backend = DriverBackend::connect(&config).await?;
    backend.ping().await?;
    Ok(backend)
}

/// Revokes the leases taken so far, when a later instance could not be connected.
async fn abandon(renewers: Vec<Arc<RenewerHandle>>, failure: TypeqlError) -> TypeqlError {
    for renewer in &renewers {
        renewer.shutdown().await;
    }
    failure
}

fn log_connection_rotated(mount: &str, role: &str) {
    info!(
        mount = %mount,
        role = %role,
        "connection reconnected and swapped after credential rotation"
    );
}
