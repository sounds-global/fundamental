//! [`BeginOptions`]: what one transaction is opened with.

use std::time::Duration;

/// The limits one transaction is opened with, over the ones its backend was configured with.
///
/// A field left `None` keeps the backend's own setting: for
/// [`DriverBackend`](crate::DriverBackend), the
/// [`transaction_timeout`](crate::TypeqlConfig::transaction_timeout) and the
/// [`schema_lock_timeout`](crate::TypeqlConfig::schema_lock_timeout) of its configuration.
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_typeql::BeginOptions;
///
/// let options = BeginOptions::new().timeout(Duration::from_secs(5));
///
/// assert_eq!(options.timeout, Some(Duration::from_secs(5)));
/// assert_eq!(options.schema_lock_timeout, None);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BeginOptions {
    /// How long the transaction may stay open before the server ends it.
    pub timeout: Option<Duration>,

    /// How long opening the transaction waits for the schema lock.
    pub schema_lock_timeout: Option<Duration>,
}

impl BeginOptions {
    /// Options that keep every setting of the backend.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            timeout: None,
            schema_lock_timeout: None,
        }
    }

    /// Sets how long the transaction may stay open.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Sets how long opening the transaction waits for the schema lock.
    #[must_use]
    pub const fn schema_lock_timeout(mut self, timeout: Duration) -> Self {
        self.schema_lock_timeout = Some(timeout);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_options_keep_every_setting_of_the_backend() {
        assert_eq!(BeginOptions::new(), BeginOptions::default());
        assert_eq!(BeginOptions::new().timeout, None);
        assert_eq!(BeginOptions::new().schema_lock_timeout, None);
    }

    #[test]
    fn each_setter_reaches_its_own_field() {
        let options = BeginOptions::new()
            .timeout(Duration::from_millis(500))
            .schema_lock_timeout(Duration::from_secs(2));
        assert_eq!(options.timeout, Some(Duration::from_millis(500)));
        assert_eq!(options.schema_lock_timeout, Some(Duration::from_secs(2)));
    }
}
