//! [`open_pools`]: the app's SQL pools, opened through the credential source their settings name.

use std::time::Instant;

use fundamental_config::AppSettings;
use fundamental_core::AnyError;
use fundamental_sql::SqlConnections;
use tracing::{debug, info, instrument};

use crate::credential_source::CredentialSource;
use crate::declared_pools::DeclaredPools;
use crate::surface::Surface;

/// Opens every SQL pool `settings` declare, each through the credential source it names.
///
/// The vault is asked of `source` only when a pool leases its credential from it, so an app
/// whose pools carry their credential in their URL opens them exactly as it would with no vault.
///
/// # Errors
/// [`AppError::CredentialSourceUnreachable`](crate::AppError::CredentialSourceUnreachable) when the vault cannot be logged in to or will not
/// lease a credential; whatever [`SqlConnections::from_settings`] refuses otherwise.
#[instrument(skip_all, fields(app = settings.name()))]
pub(crate) async fn open_pools(
    settings: &AppSettings,
    source: &CredentialSource,
) -> Result<SqlConnections, AnyError> {
    let started = Instant::now();
    let config = settings.config();
    let declared = DeclaredPools::of(&config.database, SQL);
    let vault = if declared.leasing.is_empty() {
        debug!("no pool leases its credential, so no credential source is opened");
        None
    } else {
        info!(
            pools = ?declared.leasing,
            vault.enabled = config.secrets.enabled,
            "pools lease their credential, so the credential source is opened"
        );
        source.client(Surface::Pools).await?
    };
    let connections =
        SqlConnections::from_settings(&config.database, settings.environment(), vault.as_ref())
            .await
            .map_err(CredentialSource::refused_lease)?;
    info!(
        pools = ?declared.names,
        leasing = ?declared.leasing,
        elapsed = ?started.elapsed(),
        "the SQL pools are opened"
    );
    Ok(connections)
}

/// The engine a SQL pool's `ConnectionRef` names.
const SQL: &str = "sql";

#[cfg(test)]
mod tests {
    use std::fs::write;

    use fundamental_core::Environment;
    use tempfile::tempdir;
    use tracing_test::traced_test;

    use super::*;

    #[tokio::test]
    #[traced_test]
    async fn opening_pools_is_logged_with_how_long_it_took_and_the_pools() {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = { port = 18080 }\n",
        )
        .expect("written");
        let settings = AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads");
        let source = crate::credential_source::CredentialSource::new(&Default::default());

        open_pools(&settings, &source).await.expect("opened");

        logs_assert(|lines: &[&str]| {
            match lines
                .iter()
                .filter(|line| line.contains("the SQL pools are opened"))
                .collect::<Vec<_>>()
                .as_slice()
            {
                [line] if line.contains("elapsed=") && line.contains("pools=") => Ok(()),
                other => Err(format!(
                    "one event with `elapsed` and `pools`, got {other:?}"
                )),
            }
        });
    }
}
