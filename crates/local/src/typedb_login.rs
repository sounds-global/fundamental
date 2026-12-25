//! [`TypedbLogin`] — the user an app connects to the local TypeDB node as.

use std::fmt::{Debug, Formatter, Result as FmtResult};

/// A TypeDB user and its password, as an app's settings write them.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedbLogin {
    name: String,
    password: String,
}

impl TypedbLogin {
    /// The user `name`, signing in with `password`.
    pub(crate) const fn new(name: String, password: String) -> Self {
        Self { name, password }
    }

    /// The user's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The password, for the one request that sets it.
    pub(crate) fn password(&self) -> &str {
        &self.password
    }
}

impl Debug for TypedbLogin {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("TypedbLogin")
            .field("name", &self.name)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::TypedbLogin;

    #[test]
    fn a_login_never_shows_its_password() {
        let login = TypedbLogin::new("library".to_owned(), "s3cret".to_owned());
        let shown = format!("{login:?}");
        assert!(shown.contains("library"), "{shown}");
        assert!(!shown.contains("s3cret"), "{shown}");
    }
}
