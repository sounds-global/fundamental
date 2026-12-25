//! TypeDB connection settings.

use super::CredentialSource;
use crate::settings::TlsPosture;
use fundamental_core::secrets::InMemorySecretString;
use serde::{Deserialize, Serialize};

/// TypeDB configuration; an unknown key is refused rather than silently dropped.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TypeqlSettings {
    /// The server's address, as `host:port`.
    pub address: String,
    /// The database every transaction opens on.
    pub database: String,
    /// How this connection's transport security is arranged.
    ///
    /// Absent, it is the posture every connection starts from, [`TlsPosture::Disabled`], as for
    /// SQL and CQL: a local server works without a certificate, a deployed load is refused
    /// until a posture is declared, and the connection built from it is encrypted all the
    /// same outside a debug build in a local environment.
    pub tls: TlsPosture,
    /// Path to the CA certificate (PEM) that signs the server's certificate.
    #[serde(deserialize_with = "crate::settings::empty_as_none")]
    pub tls_ca_cert_path: Option<String>,
    /// Username; ignored for [`CredentialSource::VaultDynamic`], which leases one.
    pub username: Option<String>,
    /// Password, redacted when serialized; ignored for [`CredentialSource::VaultDynamic`].
    #[serde(default)]
    pub password: InMemorySecretString,
    /// Where this instance's credentials come from (static or Vault dynamic).
    #[serde(default)]
    pub credentials: CredentialSource,
    /// How long a request outside a transaction may take, in seconds.
    pub request_timeout_secs: u64,
    /// How long a transaction may stay open, in seconds; absent leaves the server's own limit.
    pub transaction_timeout_secs: Option<u64>,
    /// How long opening a transaction waits for the schema lock, in seconds; absent leaves the
    /// server's own limit.
    pub schema_lock_timeout_secs: Option<u64>,
    /// The elapsed time, in milliseconds, above which a query is also recorded as slow.
    pub slow_query_threshold_ms: u64,
}

impl Default for TypeqlSettings {
    fn default() -> Self {
        Self {
            address: "localhost:1729".to_string(),
            database: "app".to_string(),
            tls: TlsPosture::default(),
            tls_ca_cert_path: None,
            username: None,
            password: InMemorySecretString::default(), // absent
            credentials: CredentialSource::default(),
            request_timeout_secs: 30,
            transaction_timeout_secs: None,
            schema_lock_timeout_secs: None,
            slow_query_threshold_ms: 1000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TypeqlSettings;
    use crate::settings::{CqlSettings, SqlSettings, TlsPosture};

    #[test]
    fn an_undeclared_posture_is_the_one_every_engine_starts_from() {
        let settings: TypeqlSettings =
            toml::from_str("database = \"library\"\n").expect("a section with one key");
        assert_eq!(settings.tls, TlsPosture::default());
        assert_eq!(settings.tls, CqlSettings::default().tls);
        assert_eq!(settings.tls, SqlSettings::default().tls);
        assert!(!settings.tls.is_encrypted_in_transit());
    }

    #[test]
    fn a_declared_posture_is_read_in_each_of_its_spellings() {
        for (written, posture) in [
            ("\"enabled\"", TlsPosture::Enabled),
            ("\"terminated_upstream\"", TlsPosture::TerminatedUpstream),
            ("\"disabled\"", TlsPosture::Disabled),
            ("true", TlsPosture::Enabled),
        ] {
            let settings: TypeqlSettings =
                toml::from_str(&format!("tls = {written}\n")).expect("a posture");
            assert_eq!(settings.tls, posture, "{written}");
        }
    }

    #[test]
    fn a_key_this_engine_cannot_read_refuses_rather_than_vanishing() {
        let refusal =
            toml::from_str::<TypeqlSettings>("database = \"library\"\nmax_connections = 8\n")
                .expect_err("a key this type has no field for must not deserialize");
        assert!(
            format!("{refusal}").contains("max_connections"),
            "{refusal}"
        );
    }

    #[test]
    fn a_section_that_names_only_its_database_keeps_every_default() {
        let settings: TypeqlSettings =
            toml::from_str("database = \"library\"\n").expect("a section with one key");
        assert_eq!(settings.database, "library");
        assert_eq!(settings.address, "localhost:1729");
        assert_eq!(settings.request_timeout_secs, 30);
        assert_eq!(settings.transaction_timeout_secs, None);
        assert_eq!(settings.slow_query_threshold_ms, 1000);
        assert!(!settings.credentials.requires_secret_manager());
    }

    #[test]
    fn a_leased_credential_is_named_by_its_mount_and_role() {
        let settings: TypeqlSettings = toml::from_str(
            "database = \"library\"\n[credentials]\nsource = \"vault_dynamic\"\nmount = \"database\"\nrole = \"app-typeql\"\n",
        )
        .expect("a credentials sub-table");
        assert!(settings.credentials.requires_secret_manager());
    }
}
