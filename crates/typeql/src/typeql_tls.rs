//! [`TypeqlTls`]: whether and how a connection is encrypted.

use std::path::PathBuf;

/// How the connection to TypeDB is encrypted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TypeqlTls {
    /// Encrypted, and the server's certificate is verified against the system's trust roots.
    #[default]
    SystemRoots,
    /// Encrypted, and the server's certificate is verified against the CA certificate at this
    /// path.
    RootCa(PathBuf),
    /// Not encrypted: the password travels in plain text. For a local server only.
    Disabled,
}

impl TypeqlTls {
    /// Whether the connection is encrypted.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        !matches!(self, Self::Disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_is_on_unless_it_is_turned_off() {
        assert!(TypeqlTls::default().is_enabled());
        assert!(TypeqlTls::RootCa(PathBuf::from("/ca.pem")).is_enabled());
        assert!(!TypeqlTls::Disabled.is_enabled());
    }
}
