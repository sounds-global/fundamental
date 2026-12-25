//! [`open_typeql_pools`]: the app's TypeDB pools, opened through the credential source their
//! settings name.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use fundamental_config::AppSettings;
use fundamental_core::AnyError;
use fundamental_typeql::TypeqlConnections;
use tracing::{debug, info, instrument};

use crate::credential_source::CredentialSource;
use crate::declared_pools::DeclaredPools;
use crate::surface::Surface;

/// Opens every TypeDB pool `settings` declare, each through the credential source it names.
///
/// As `open_pools` opens the SQL ones: every pool is connected
/// and its database asked for before this returns, and the vault is asked of `source` only when
/// a pool leases its credential from it. An app that declares no `[database.typeql]` opens
/// nothing.
///
/// # Errors
/// [`AppError::CredentialSourceUnreachable`](crate::AppError::CredentialSourceUnreachable) when
/// the vault cannot be logged in to or will not lease a credential; whatever
/// [`TypeqlConnections::from_settings`] refuses otherwise.
#[instrument(skip_all, fields(app = settings.name()))]
async fn open_typeql_pools(
    settings: &AppSettings,
    source: &CredentialSource,
) -> Result<TypeqlConnections, AnyError> {
    let started = Instant::now();
    let config = settings.config();
    let declared = DeclaredPools::of(&config.database, TYPEQL);
    if declared.names.is_empty() {
        debug!("the app declares no TypeDB pool, so none is opened");
        return Ok(TypeqlConnections::new(None, HashMap::new()));
    }
    let vault = if declared.leasing.is_empty() {
        debug!("no TypeDB pool leases its credential, so no credential source is opened");
        None
    } else {
        info!(
            pools = ?declared.leasing,
            vault.enabled = config.secrets.enabled,
            "TypeDB pools lease their credential, so the credential source is opened"
        );
        source.client(Surface::TypeqlPools).await?
    };
    let connections =
        TypeqlConnections::from_settings(&config.database, settings.environment(), vault.as_ref())
            .await
            .map_err(CredentialSource::refused_typeql_lease)?;
    info!(
        pools = ?declared.names,
        leasing = ?declared.leasing,
        elapsed = ?started.elapsed(),
        "the TypeDB pools are opened"
    );
    Ok(connections)
}

/// [`open_typeql_pools`] as a boxed future, which is what every caller awaits.
///
/// The driver's connect future is deep: awaited as its own type inside a serve's future, it
/// takes the compiler past its query depth in the app's binary. Erased here, it costs one
/// allocation per start.
pub(crate) fn open_typeql_pools_erased<'a>(
    settings: &'a AppSettings,
    source: &'a CredentialSource,
) -> Pin<Box<dyn Future<Output = Result<TypeqlConnections, AnyError>> + Send + 'a>> {
    Box::pin(open_typeql_pools(settings, source))
}

/// The engine a TypeDB pool's `ConnectionRef` names.
const TYPEQL: &str = "typeql";

#[cfg(test)]
mod tests {
    use std::fs::write;

    use fundamental_core::Environment;
    use tempfile::tempdir;
    use tracing_test::traced_test;

    use super::*;

    fn settings(sections: &str) -> AppSettings {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            format!(
                "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = {{ port = 18080 }}\n{sections}"
            ),
        )
        .expect("written");
        AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads")
    }

    fn source() -> CredentialSource {
        CredentialSource::new(&Default::default())
    }

    #[tokio::test]
    #[traced_test]
    async fn an_app_that_declares_no_typedb_pool_opens_none() {
        let connections = open_typeql_pools(&settings(""), &source())
            .await
            .expect("nothing to open");

        assert!(connections.instances().is_empty());
        assert!(logs_contain(
            "the app declares no TypeDB pool, so none is opened"
        ));
        assert!(!logs_contain("the TypeDB pools are opened"));
    }

    #[tokio::test]
    async fn a_pool_whose_server_does_not_answer_stops_the_start() {
        let declared = settings(
            "[apps.www.database.typeql]\naddress = \"127.0.0.1:1\"\ndatabase = \"www\"\n\
             username = \"www\"\npassword = \"www\"\nrequest_timeout_secs = 1\n",
        );

        let refused = open_typeql_pools(&declared, &source())
            .await
            .expect_err("nothing listens there");

        assert_eq!(refused.get().error_code(), "TYPEQL_008", "{refused:?}");
    }

    #[tokio::test]
    async fn a_pool_leasing_from_a_disabled_vault_is_refused_naming_its_mount_and_role() {
        let declared = settings(
            "[apps.www.database.typeql]\naddress = \"127.0.0.1:1\"\ndatabase = \"www\"\n\
             [apps.www.database.typeql.credentials]\nsource = \"vault_dynamic\"\n\
             mount = \"database\"\nrole = \"www-typeql\"\n",
        );

        let refused = open_typeql_pools(&declared, &source())
            .await
            .expect_err("no vault to lease from");

        assert_eq!(refused.get().error_code(), "TYPEQL_015", "{refused:?}");
        let developer = refused.get().developer_message().unwrap_or_default();
        assert!(developer.contains("mount='database'"), "{developer}");
        assert!(developer.contains("role='www-typeql'"), "{developer}");
    }
}
