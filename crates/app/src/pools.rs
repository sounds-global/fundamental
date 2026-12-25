//! [`Pools`]: every database pool an app is served with.

use std::future::Future;
use std::pin::Pin;

use fundamental_config::AppSettings;
use fundamental_core::AnyError;
use fundamental_sql::SqlConnections;
use prometheus::Registry;

use crate::AppError;
use crate::credential_source::CredentialSource;
use crate::open_pools::open_pools;
use crate::register_pool_metrics::register_pool_metrics;

/// The pools of every engine the app opens itself: SQL always, TypeDB with the `typeql`
/// feature.
///
/// One value, so each step of a start (open, check, register the metrics) is written once for
/// all the engines, and an engine a build leaves out costs it nothing.
#[derive(Debug, Clone)]
pub(crate) struct Pools {
    /// The SQL pools, `[database.sql]` and each `[database.sql.<domain>]`.
    pub(crate) sql: SqlConnections,
    /// The TypeDB pools, `[database.typeql]` and each `[database.typeql.<domain>]`.
    #[cfg(feature = "typeql")]
    pub(crate) typeql: fundamental_typeql::TypeqlConnections,
}

impl Pools {
    /// The SQL pools `sql`, and no pool of any other engine.
    pub(crate) fn of_sql(sql: SqlConnections) -> Self {
        Self {
            sql,
            #[cfg(feature = "typeql")]
            typeql: fundamental_typeql::TypeqlConnections::new(None, Default::default()),
        }
    }

    /// Every pool `settings` declare, connected: the SQL ones, then the TypeDB ones, each
    /// through the credential source it names.
    ///
    /// A boxed future: the drivers' connect futures are deep, and awaited as their own types
    /// inside a serve's future they take the compiler past its query depth in the app's
    /// binary. Erased here, they cost one allocation per start.
    ///
    /// # Errors
    /// [`AppError::CredentialSourceUnreachable`] when the vault cannot be logged in to or will
    /// not lease a credential; whatever an engine refuses otherwise.
    pub(crate) fn open<'a>(
        settings: &'a AppSettings,
        source: &'a CredentialSource,
    ) -> Pin<Box<dyn Future<Output = Result<Self, AnyError>> + Send + 'a>> {
        Box::pin(async move {
            Ok(Self {
                sql: open_pools(settings, source).await?,
                #[cfg(feature = "typeql")]
                typeql: crate::open_typeql_pools::open_typeql_pools_erased(settings, source)
                    .await?,
            })
        })
    }

    /// The pools [`open`](Self::open) would open, every setting checked and none connected.
    ///
    /// # Errors
    /// What [`SqlConnections::unconnected`] or, with the `typeql` feature,
    /// `TypeqlConnections::unconnected` refuses.
    pub(crate) fn unconnected(settings: &AppSettings) -> Result<Self, AnyError> {
        let database = &settings.config().database;
        Ok(Self {
            sql: SqlConnections::unconnected(database, settings.environment())?,
            #[cfg(feature = "typeql")]
            typeql: fundamental_typeql::TypeqlConnections::unconnected(
                database,
                settings.environment(),
            )?,
        })
    }

    /// These pools recording through metrics registered in `registry`.
    ///
    /// # Errors
    /// [`AppError::MetricsRefused`] when the registry refuses a metric.
    pub(crate) fn observed(self, registry: &Registry) -> Result<Self, AppError> {
        Ok(Self {
            sql: register_pool_metrics(registry, self.sql)?,
            #[cfg(feature = "typeql")]
            typeql: crate::register_typeql_metrics::register_typeql_metrics(registry, self.typeql)?,
        })
    }
}
