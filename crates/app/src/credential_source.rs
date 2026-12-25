//! [`CredentialSource`]: the one vault session an app holds for one serve.

use std::fmt;
use std::sync::Arc;

use fundamental_config::settings::VaultSettings;
use fundamental_core::AnyError;
use fundamental_secrets::VaultClient;
use fundamental_sql::SqlError;
use tokio::sync::OnceCell;
use tracing::{debug, info, instrument};

use crate::AppError;
use crate::surface::Surface;

/// The vault an app's surfaces share: logged in to lazily, at most once per serve.
///
/// Every surface that needs the vault (the SQL and TypeDB pools that lease, the worker's NATS credential,
/// the sync server's CQL store, the app's state) takes the client from here, so the app has one
/// token and one renewer, and a refused login ([`client`](Self::client)) or lease
/// ([`refused_lease`](Self::refused_lease)) is mapped to [`AppError::CredentialSourceUnreachable`]
/// in this one type. A clone shares the session.
#[derive(Clone)]
pub(crate) struct CredentialSource {
    settings: Arc<VaultSettings>,
    session: Arc<OnceCell<Option<VaultClient>>>,
}

impl CredentialSource {
    /// The source `settings` configure; nothing is logged in to yet.
    pub(crate) fn new(settings: &VaultSettings) -> Self {
        Self {
            settings: Arc::new(settings.clone()),
            session: Arc::new(OnceCell::new()),
        }
    }

    /// The vault client, logged in on the first call; `None` when `[vault]` is disabled.
    ///
    /// `surface` names who asked, for the logs: the login event names the surface that ran it,
    /// and a later call logs that it took the session already held.
    ///
    /// # Errors
    /// [`AppError::CredentialSourceUnreachable`] when the vault cannot be reached or refuses
    /// the app's login. A failed login is not remembered: the next surface to ask tries again.
    #[instrument(skip(self), fields(surface = surface.as_str(), enabled = self.settings.enabled))]
    pub(crate) async fn client(&self, surface: Surface) -> Result<Option<VaultClient>, AppError> {
        let mut logged_in_here = false;
        let client = self
            .session
            .get_or_try_init(|| async {
                logged_in_here = true;
                info!(surface = surface.as_str(), "the app logs in to the vault");
                VaultClient::from_settings(&self.settings)
                    .await
                    .map_err(|source| AppError::CredentialSourceUnreachable {
                        source: AnyError::new(source),
                    })
            })
            .await?
            .clone();
        if !logged_in_here {
            debug!("the app's vault session is shared, not logged in to again");
        }
        Ok(client)
    }

    /// The error a pool's refused lease is: [`AppError::CredentialSourceUnreachable`] for
    /// [`SqlError::CredentialUnleased`], any other `error` unchanged.
    pub(crate) fn refused_lease(error: SqlError) -> AnyError {
        match error {
            unleased @ SqlError::CredentialUnleased { .. } => {
                AppError::CredentialSourceUnreachable {
                    source: AnyError::new(unleased),
                }
                .into()
            }
            other => other.into(),
        }
    }

    /// The error a TypeDB pool's refused lease is: [`AppError::CredentialSourceUnreachable`]
    /// for [`TypeqlError::CredentialUnleased`](fundamental_typeql::TypeqlError::CredentialUnleased),
    /// any other `error` unchanged.
    #[cfg(feature = "typeql")]
    pub(crate) fn refused_typeql_lease(error: fundamental_typeql::TypeqlError) -> AnyError {
        match error {
            unleased @ fundamental_typeql::TypeqlError::CredentialUnleased { .. } => {
                AppError::CredentialSourceUnreachable {
                    source: AnyError::new(unleased),
                }
                .into()
            }
            other => other.into(),
        }
    }
}

impl fmt::Debug for CredentialSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialSource")
            .field("enabled", &self.settings.enabled)
            .field("logged_in", &self.session.initialized())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{from_value, json};

    use super::*;

    #[tokio::test]
    async fn a_disabled_vault_gives_no_client() {
        let source = CredentialSource::new(&VaultSettings::default());

        assert!(
            source
                .client(Surface::State)
                .await
                .expect("no login")
                .is_none()
        );
        assert!(
            source
                .client(Surface::Worker)
                .await
                .expect("no login")
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_refused_login_is_the_coded_error_and_is_tried_again() {
        let settings: VaultSettings = from_value(json!({
            "enabled": true,
            "address": "http://127.0.0.1:1",
            "auth": { "method": "app_role", "role_id": "www", "secret_id": "www-secret" },
        }))
        .expect("vault settings");
        let source = CredentialSource::new(&settings);

        for surface in [Surface::Pools, Surface::Worker] {
            let error = source.client(surface).await.expect_err("no vault there");
            assert!(
                matches!(error, AppError::CredentialSourceUnreachable { .. }),
                "{error:?}"
            );
        }
    }

    #[test]
    fn the_debug_form_names_no_secret() {
        let source = CredentialSource::new(&VaultSettings::default());

        assert_eq!(
            format!("{source:?}"),
            "CredentialSource { enabled: false, logged_in: false }"
        );
    }
}
