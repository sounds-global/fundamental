//! [`ServiceName`] — what a local service is called in a name, a container and a variable.

use std::fmt;

/// The name of a `[local.services]` entry: a lower-case letter, then up to 31 lower-case
/// letters, digits and single inner hyphens (`mail`, `object-store`).
///
/// That is one DNS label, a part of a container's name (parts are joined by `_`, which no name
/// holds) and, upper-cased with `_` for `-`, the prefix of the service's variables.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServiceName(String);

impl ServiceName {
    /// The longest name there is.
    pub const MAX: usize = 32;

    /// Parses `text` as a service name, or `None` when it is not one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::is_name(text).then(|| Self(text.to_owned()))
    }

    /// Whether `text` is shaped as a service name, which a port and a volume are named like too.
    #[must_use]
    pub fn is_name(text: &str) -> bool {
        let bytes = text.as_bytes();
        (1..=Self::MAX).contains(&bytes.len())
            && bytes.first().is_some_and(u8::is_ascii_lowercase)
            && bytes.last().is_some_and(|byte| *byte != b'-')
            && !text.contains("--")
            && bytes
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `name` as a part of a variable's name: upper case, `_` for `-` (`OBJECT_STORE`).
    #[must_use]
    pub fn variable_part(name: &str) -> String {
        name.to_ascii_uppercase().replace('-', "_")
    }
}

impl fmt::Display for ServiceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::ServiceName;

    #[test]
    fn a_service_name_is_a_label_a_container_part_and_a_variable_prefix() {
        for name in ["mail", "object-store", "s3", "a"] {
            assert_eq!(
                ServiceName::parse(name).map(|name| name.to_string()),
                Some(name.to_owned())
            );
        }
        assert_eq!(ServiceName::variable_part("object-store"), "OBJECT_STORE");
    }

    #[test]
    fn a_name_that_is_not_all_three_is_refused() {
        let long = "a".repeat(ServiceName::MAX + 1);
        for refused in [
            "", "Mail", "1mail", "-mail", "mail-", "my_mail", "my--mail", "my.mail", "my mail",
            &long,
        ] {
            assert_eq!(ServiceName::parse(refused), None, "{refused:?}");
        }
    }
}
