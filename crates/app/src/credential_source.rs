//! [`CredentialSource`]: the one vault session an app holds for one serve.

use std::fmt;
use std::sync::Arc;

use fundamental_config::settings::VaultSettings;
use fundamental_core::AnyError;
use fundamental_secrets::VaultClient;
use tokio::sync::OnceCell;
use tracing::{debug, info, instrument};

use crate::AppError;

/// The vault an app's surfaces share: logged in to lazily, at most once per serve.
///
/// Every surface that needs the vault (the SQL pools that lease, the worker's NATS credential,
/// the sync server's CQL store, the app's state) takes the client from here, so the app has one
/// token and one renewer, and a refused login or lease is mapped to
/// [`AppError::CredentialSourceUnreachable`] in this one place. A clone shares the session.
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
    /// `surface` names who asked, for the logs.
    ///
    /// # Errors
    /// [`AppError::CredentialSourceUnreachable`] when the vault cannot be reached or refuses
    /// the app's login. A failed login is not remembered: the next surface to ask tries again.
    #[instrument(skip(self), fields(enabled = self.settings.enabled))]
    pub(crate) async fn client(
        &self,
        surface: &'static str,
    ) -> Result<Option<VaultClient>, AppError> {
        if self.session.initialized() {
            debug!("the app's vault session is shared, not logged in to again");
        }
        self.session
            .get_or_try_init(|| async {
                info!("the app logs in to the vault");
                VaultClient::from_settings(&self.settings)
                    .await
                    .map_err(|source| AppError::CredentialSourceUnreachable {
                        source: AnyError::new(source),
                    })
            })
            .await
            .cloned()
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
    use super::*;

    #[tokio::test]
    async fn a_disabled_vault_gives_no_client() {
        let source = CredentialSource::new(&VaultSettings::default());

        assert!(source.client("state").await.expect("no login").is_none());
        assert!(source.client("worker").await.expect("no login").is_none());
    }

    #[tokio::test]
    async fn a_refused_login_is_the_coded_error_and_is_tried_again() {
        let settings: VaultSettings = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "address": "http://127.0.0.1:1",
            "auth": { "method": "app_role", "role_id": "www", "secret_id": "www-secret" },
        }))
        .expect("vault settings");
        let source = CredentialSource::new(&settings);

        for surface in ["pools", "worker"] {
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
