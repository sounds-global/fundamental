//! [`open_pools`]: the app's SQL pools, opened through the credential source their settings name.

use fundamental_config::AppSettings;
use fundamental_config::settings::DatabaseSettings;
use fundamental_core::AnyError;
use fundamental_secrets::VaultClient;
use fundamental_sql::{SqlConnections, SqlError};
use tracing::{debug, info, instrument};

use crate::AppError;

/// Opens every SQL pool `settings` declare, each through the credential source it names.
///
/// The vault is logged in to only when a pool leases its credential from it, so an app whose
/// pools carry their credential in their URL opens them exactly as it would with no vault.
///
/// # Errors
/// [`AppError::CredentialSourceUnreachable`] when the vault cannot be logged in to or will not
/// lease a credential; whatever [`SqlConnections::from_settings`] refuses otherwise.
#[instrument(skip_all, fields(app = settings.name()))]
pub(crate) async fn open_pools(settings: &AppSettings) -> Result<SqlConnections, AnyError> {
    let config = settings.config();
    let leasing = leasing_pools(&config.database);
    let vault = if leasing.is_empty() {
        debug!("no pool leases its credential, so no credential source is opened");
        None
    } else {
        info!(
            pools = ?leasing,
            vault.enabled = config.secrets.enabled,
            "pools lease their credential, so the credential source is opened"
        );
        VaultClient::from_settings(&config.secrets)
            .await
            .map_err(|source| AppError::CredentialSourceUnreachable {
                source: AnyError::new(source),
            })?
    };
    match SqlConnections::from_settings(&config.database, settings.environment(), vault.as_ref())
        .await
    {
        Ok(connections) => Ok(connections),
        Err(unleased @ SqlError::CredentialUnleased { .. }) => {
            Err(AppError::CredentialSourceUnreachable {
                source: AnyError::new(unleased),
            }
            .into())
        }
        Err(refused) => Err(refused.into()),
    }
}

/// The SQL pools in `database` that lease their credential, by domain; `default` is
/// `[database.sql]`.
///
/// Read from [`DatabaseSettings::connections`], so the rule for which pools lease lives with the
/// settings that declare them.
fn leasing_pools(database: &DatabaseSettings) -> Vec<&str> {
    database
        .connections()
        .filter(|pool| pool.engine == SQL && pool.credentials.requires_secret_manager())
        .map(|pool| pool.name.unwrap_or(DEFAULT_POOL))
        .collect()
}

/// The engine a SQL pool's `ConnectionRef` names.
const SQL: &str = "sql";

/// How the logs name the default pool, `[database.sql]`, which has no domain.
const DEFAULT_POOL: &str = "default";

#[cfg(test)]
mod tests {
    use fundamental_config::settings::{CqlSettings, CredentialSource, SqlSettings};

    use super::*;

    fn vault() -> CredentialSource {
        CredentialSource::VaultDynamic {
            mount: "database".to_owned(),
            role: "www".to_owned(),
        }
    }

    fn leased() -> SqlSettings {
        SqlSettings {
            credentials: vault(),
            ..SqlSettings::default()
        }
    }

    #[test]
    fn no_pool_leases_when_none_is_declared() {
        assert!(leasing_pools(&DatabaseSettings::default()).is_empty());
    }

    #[test]
    fn a_pool_with_its_credential_in_its_url_leases_nothing() {
        let database = DatabaseSettings {
            sql: Some(SqlSettings::default()),
            ..DatabaseSettings::default()
        };
        assert!(leasing_pools(&database).is_empty());
    }

    #[test]
    fn the_default_and_every_named_pool_that_lease_are_named() {
        let mut database = DatabaseSettings {
            sql: Some(leased()),
            ..DatabaseSettings::default()
        };
        let named = database.named.get_or_insert_with(Default::default);
        named.sql.insert("reports".to_owned(), leased());
        named.sql.insert("audit".to_owned(), SqlSettings::default());

        assert_eq!(leasing_pools(&database), ["default", "reports"]);
    }

    #[test]
    fn a_cql_pool_that_leases_is_not_a_sql_pool_to_open() {
        let leased_cql = CqlSettings {
            credentials: vault(),
            ..CqlSettings::default()
        };
        let mut database = DatabaseSettings {
            cql: Some(leased_cql.clone()),
            ..DatabaseSettings::default()
        };
        let named = database.named.get_or_insert_with(Default::default);
        named.cql.insert("events".to_owned(), leased_cql);

        assert!(leasing_pools(&database).is_empty());
    }
}
