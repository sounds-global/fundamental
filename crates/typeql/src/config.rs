//! TypeDB connection configuration.

use std::path::PathBuf;
use std::time::Duration;

use fundamental_core::secrets::SecretString;

use crate::{ConflictRetry, TypeqlTls};

/// Configuration for a connection to one TypeDB database.
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_typeql::TypeqlConfig;
///
/// let config = TypeqlConfig::new("typedb.internal:1729", "library")
///     .with_credentials("app", "s3cret")
///     .transaction_timeout(Duration::from_secs(30));
///
/// assert!(config.is_tls_enabled());
/// assert!(!format!("{config:?}").contains("s3cret"));
/// ```
#[derive(Debug, Clone)]
pub struct TypeqlConfig {
    /// The server's address, as `host:port`. TypeDB listens for the driver on port 1729.
    pub address: String,

    /// The database every transaction of the pool opens on. It must exist.
    pub database: String,

    /// The user to connect as. A secret, as leased credentials make it one.
    pub username: Option<SecretString>,

    /// The user's password.
    pub password: Option<SecretString>,

    /// How the connection is encrypted. On, against the system's trust roots, unless set.
    pub tls: TypeqlTls,

    /// How long a request outside a transaction may take: connecting, and opening a
    /// transaction.
    pub request_timeout: Duration,

    /// How long a transaction may stay open before the server ends it, or `None` for the
    /// server's own limit.
    pub transaction_timeout: Option<Duration>,

    /// How long opening a transaction waits for the schema lock, or `None` for the server's
    /// own limit.
    pub schema_lock_timeout: Option<Duration>,

    /// How a conflicting transaction is run again.
    pub retry: ConflictRetry,
}

impl TypeqlConfig {
    /// A configuration for `database` on the server at `address`, encrypted, with no
    /// credentials yet.
    #[must_use]
    pub fn new(address: impl Into<String>, database: impl Into<String>) -> Self {
        Self {
            address: address.into(),
            database: database.into(),
            username: None,
            password: None,
            tls: TypeqlTls::default(),
            request_timeout: Duration::from_secs(30),
            transaction_timeout: None,
            schema_lock_timeout: None,
            retry: ConflictRetry::default(),
        }
    }

    /// The same as [`new`](Self::new), unencrypted: for a server on this machine only.
    #[must_use]
    pub fn development(address: impl Into<String>, database: impl Into<String>) -> Self {
        Self {
            tls: TypeqlTls::Disabled,
            ..Self::new(address, database)
        }
    }

    /// Sets the user and password to connect with.
    #[must_use]
    pub fn with_credentials(
        mut self,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        self.username = Some(SecretString::new(username.into()));
        self.password = Some(SecretString::new(password.into()));
        self
    }

    /// Whether both a user and a password are set.
    #[must_use]
    pub const fn has_credentials(&self) -> bool {
        self.username.is_some() && self.password.is_some()
    }

    /// Sets the database.
    #[must_use]
    pub fn database(mut self, database: impl Into<String>) -> Self {
        self.database = database.into();
        self
    }

    /// Sets how the connection is encrypted.
    #[must_use]
    pub fn tls(mut self, tls: TypeqlTls) -> Self {
        self.tls = tls;
        self
    }

    /// Verifies the server's certificate against the CA certificate at `path`.
    #[must_use]
    pub fn tls_ca_cert(mut self, path: impl Into<PathBuf>) -> Self {
        self.tls = TypeqlTls::RootCa(path.into());
        self
    }

    /// Whether the connection is encrypted.
    #[must_use]
    pub const fn is_tls_enabled(&self) -> bool {
        self.tls.is_enabled()
    }

    /// Sets how long a request outside a transaction may take.
    #[must_use]
    pub const fn request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Sets how long a transaction may stay open.
    #[must_use]
    pub const fn transaction_timeout(mut self, timeout: Duration) -> Self {
        self.transaction_timeout = Some(timeout);
        self
    }

    /// Sets how long opening a transaction waits for the schema lock.
    #[must_use]
    pub const fn schema_lock_timeout(mut self, timeout: Duration) -> Self {
        self.schema_lock_timeout = Some(timeout);
        self
    }

    /// Sets how a conflicting transaction is run again.
    #[must_use]
    pub fn with_retry(mut self, retry: ConflictRetry) -> Self {
        self.retry = retry;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_configuration_is_encrypted_and_has_no_credentials() {
        let config = TypeqlConfig::new("db:1729", "library");
        assert_eq!(config.address, "db:1729");
        assert_eq!(config.database, "library");
        assert_eq!(config.tls, TypeqlTls::SystemRoots);
        assert!(!config.has_credentials());
        assert_eq!(config.transaction_timeout, None);
    }

    #[test]
    fn a_development_configuration_is_unencrypted() {
        let config = TypeqlConfig::development("127.0.0.1:1729", "library");
        assert!(!config.is_tls_enabled());
    }

    #[test]
    fn credentials_are_redacted_in_debug_and_readable_for_connecting() {
        let config = TypeqlConfig::new("db:1729", "library").with_credentials("leased", "pw-123");
        assert!(config.has_credentials());
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("leased"), "{rendered}");
        assert!(!rendered.contains("pw-123"), "{rendered}");
        assert_eq!(
            config
                .password
                .as_ref()
                .map(|secret| secret.expose().as_str()),
            Some("pw-123")
        );
    }

    #[test]
    fn a_ca_certificate_keeps_encryption_on() {
        let config = TypeqlConfig::development("db:1729", "library").tls_ca_cert("/etc/ca.pem");
        assert_eq!(config.tls, TypeqlTls::RootCa(PathBuf::from("/etc/ca.pem")));
        assert!(config.is_tls_enabled());
    }

    #[test]
    fn every_setter_reaches_its_field() {
        let config = TypeqlConfig::new("db:1729", "library")
            .database("archive")
            .tls(TypeqlTls::Disabled)
            .request_timeout(Duration::from_secs(5))
            .transaction_timeout(Duration::from_secs(60))
            .schema_lock_timeout(Duration::from_secs(2))
            .with_retry(ConflictRetry::never());
        assert_eq!(config.database, "archive");
        assert_eq!(config.tls, TypeqlTls::Disabled);
        assert_eq!(config.request_timeout, Duration::from_secs(5));
        assert_eq!(config.transaction_timeout, Some(Duration::from_secs(60)));
        assert_eq!(config.schema_lock_timeout, Some(Duration::from_secs(2)));
        assert_eq!(config.retry.max_retries, 0);
    }
}
