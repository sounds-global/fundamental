//! [`test_node_config`]: the connection every test path opens against the local server.

use crate::TypeqlConfig;

/// A development config for `database` on the local test server at `address`.
///
/// Unencrypted, and with the credentials the `typedb/typedb` image starts with: a test server
/// is published on loopback only and holds nothing but test data.
#[must_use]
pub fn test_node_config(address: impl Into<String>, database: impl Into<String>) -> TypeqlConfig {
    TypeqlConfig::development(address, database).with_credentials("admin", "password")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_node_is_reached_unencrypted_with_the_images_credentials() {
        let config = test_node_config("127.0.0.1:1729", "t_x");
        assert!(!config.is_tls_enabled());
        assert!(config.has_credentials());
        assert_eq!(config.database, "t_x");
    }
}
