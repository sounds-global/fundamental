//! [`typeql_pool`]: an app's TypeDB pool, for the app's binaries that do not serve it.

use fundamental_config::AppSettings;
use fundamental_core::AnyError;
use fundamental_typeql::TypeqlPool;
use tracing::instrument;

use crate::credential_source::CredentialSource;
use crate::open_typeql_pools::open_typeql_pools_erased;

/// The TypeDB pool of `domain`, opened as the app `settings` were loaded for opens it when it
/// serves; `"default"` is the app's `[database.typeql]`.
///
/// For a binary beside the app that is not the app: its migration runner names this as its
/// connection, so it reaches the database the app serves over, with the same TLS posture and
/// through the same credential source, the vault included.
///
/// ```rust,no_run
/// # async fn run() -> Result<(), fundamental_core::AnyError> {
/// use fundamental_app::typeql_pool;
/// use fundamental_config::AppSettings;
///
/// let settings = AppSettings::load("main")?;
/// let pool = typeql_pool(&settings, "default").await?;
/// pool.ping().await?;
/// # Ok(())
/// # }
/// ```
///
/// A served app never calls it: [`Served::typeql_pool`](crate::Served::typeql_pool) hands out
/// the pool the app already opened. A credential leased here is renewed and rotated for as
/// long as the pool, or a clone of it, is held, so a run that outlasts a lease goes on working;
/// [`TypeqlPool::close`] revokes the lease when the run is over.
///
/// # Errors
/// [`AppError::CredentialSourceUnreachable`](crate::AppError::CredentialSourceUnreachable)
/// (`SERVE_011`) when the vault a pool leases from cannot be used; a
/// [`TypeqlError`](fundamental_typeql::TypeqlError) when a server does not answer, a database
/// does not exist, or the settings declare no TypeDB pool for `domain`.
#[instrument(skip(settings), fields(app = settings.name()))]
pub async fn typeql_pool(settings: &AppSettings, domain: &str) -> Result<TypeqlPool, AnyError> {
    let source = CredentialSource::new(&settings.config().secrets);
    let connections = open_typeql_pools_erased(settings, &source).await?;
    Ok(connections.pool_for_domain(domain)?)
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use fundamental_core::Environment;
    use tempfile::tempdir;

    use super::*;

    #[tokio::test]
    async fn an_app_that_declares_no_typedb_pool_is_refused_naming_the_domain() {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(&manifest, "[apps.main]\n").expect("written");
        let settings = AppSettings::load_in("main", &manifest, Environment::Development)
            .expect("the manifest loads");

        let refused = typeql_pool(&settings, "default")
            .await
            .expect_err("no pool is declared");

        assert_eq!(refused.get().error_code(), "TYPEQL_015", "{refused:?}");
        let developer = refused.get().developer_message().unwrap_or_default();
        assert!(developer.contains("'default'"), "{developer}");
    }
}
