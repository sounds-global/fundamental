//! [`key_manager`]: the key manager a migrate binary reseals with, from the app's settings.

use fundamental_config::settings::{EncryptionSettings, KeyBackend, VaultSettings};
use fundamental_core::AnyError;
use fundamental_db::migration::MigrationError;
use fundamental_encryption::{KeyManager, SharedKeyManager};
use fundamental_secrets::VaultClient;
use tracing::{Instrument, debug_span, info};

use super::KeysCommandError;
use super::resealable::Sealing;

/// Builds the key manager the app's `[encryption]` settings describe, the way the app itself
/// does: [`KeyManager::from_settings`], with a Vault client built from `vault` when the keys
/// are Vault-wrapped.
///
/// It is what `stale` and `reseal` open and seal with when `migrate_main!` is given no
/// `keys = <expr>`. Keys read from the environment and Vault-wrapped keys need nothing more.
/// Keys carried as configuration values are labelled for a purpose only the service declares,
/// in code ([`EncryptionSettings::with_purpose`]): an app that uses them gives the macro its
/// own key manager.
///
/// # Errors
/// [`KeysCommandError::NoKeyManager`] when the settings build none, or one that holds no key:
/// the app has no encryption configured, a key is missing, or Vault did not answer.
pub fn key_manager<'a>(
    encryption: &'a EncryptionSettings,
    vault: &'a VaultSettings,
) -> Sealing<'a, SharedKeyManager> {
    let span = debug_span!("key_manager", backend = ?encryption.backend);
    let built = async move {
        let client = if encryption.backend == KeyBackend::Vault {
            let client = VaultClient::from_settings(vault).await;
            client.map_err(|error| refused(&error))?
        } else {
            None
        };
        let keys = KeyManager::from_settings(encryption, client.as_ref()).await;
        let keys = keys.map_err(|error| refused(&error))?;
        if keys.key_ids().is_empty() {
            return Err(refused(&"the settings name no key"));
        }
        info!(keys = keys.key_ids().len(), "key manager ready for reseal");
        Ok(keys)
    };
    Box::pin(built.instrument(span))
}

/// The refusal for `reason`, which names key ids and settings and never key material.
fn refused(reason: &dyn ToString) -> MigrationError {
    AnyError::new(KeysCommandError::NoKeyManager {
        reason: reason.to_string(),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use fundamental_config::settings::{EncryptionSettings, KeyBackend, VaultSettings};
    use fundamental_core::Error as _;

    use super::key_manager;

    #[tokio::test]
    async fn settings_that_configure_no_key_are_refused_by_name() {
        let encryption = EncryptionSettings {
            backend: KeyBackend::Config,
            ..EncryptionSettings::default()
        };
        let refused = key_manager(&encryption, &VaultSettings::default())
            .await
            .expect_err("no `config_keys`");
        assert_eq!(refused.error_code(), "MIGRATE_KEYS_002");
        let said = refused.to_string();
        assert!(said.contains("no `config_keys` configured"), "{said}");
    }

    #[tokio::test]
    async fn vault_wrapped_keys_with_vault_disabled_are_refused() {
        let encryption = EncryptionSettings {
            backend: KeyBackend::Vault,
            ..EncryptionSettings::default()
        };
        let refused = key_manager(&encryption, &VaultSettings::default())
            .await
            .expect_err("no vault client");
        assert_eq!(refused.error_code(), "MIGRATE_KEYS_002");
        assert!(refused.to_string().contains("no vault client"), "{refused}");
    }
}
