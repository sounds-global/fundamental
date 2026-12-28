use fundamental_core::secrets::SecretString;

/// A short-lived key that finds one tenant's documents and can do nothing else.
///
/// [`TenantKeys`](crate::TenantKeys) mints it, and whoever holds it can search until it expires.
#[derive(Debug, Clone)]
pub struct TenantKey(SecretString);

impl TenantKey {
    /// A key an index minted, from its value. The index refuses a value it did not mint.
    #[must_use]
    pub fn new(value: SecretString) -> Self {
        Self(value)
    }

    /// Its value, for the index it is sent to.
    #[must_use]
    pub fn value(&self) -> &SecretString {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::TenantKey;
    use fundamental_core::secrets::SecretString;

    #[test]
    fn debug_does_not_print_the_value() {
        let key = TenantKey::new(SecretString::new("s3cret".to_owned()));
        assert_eq!(format!("{key:?}"), "TenantKey([REDACTED])");
        assert_eq!(key.value().expose(), "s3cret");
    }
}
