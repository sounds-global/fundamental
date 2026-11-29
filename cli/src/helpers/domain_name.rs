//! [`DomainName`]: the name of a domain crate `fun new` scaffolds.

use fundamental::core::validate::ValidationErrors;
use tracing::instrument;

use crate::helpers::{crate_name_problems, sanitize_crate_name};
use crate::{CliError, CliResult};

/// A domain's name: a valid crate name, spelled with underscores.
///
/// One spelling serves its directory (`domain/<name>/`), its package (`domain_<name>`) and the
/// Rust path code names it by, so the three always agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainName(String);

impl DomainName {
    /// The domain name `name` spells, held to the rules a project name follows.
    ///
    /// # Errors
    /// [`CliError::Validation`] holding one [`CliError::InvalidDomainName`] for each rule broken.
    #[instrument]
    pub(crate) fn parse(name: &str) -> CliResult<Self> {
        let errors = rules_broken(name);
        if errors.is_empty() {
            Ok(Self(sanitize_crate_name(name)))
        } else {
            Err(errors.into())
        }
    }

    /// The name, with underscores.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// One [`CliError::InvalidDomainName`] for each crate-name rule `name` breaks.
fn rules_broken(name: &str) -> ValidationErrors {
    let mut errors = ValidationErrors::new();
    for reason in crate_name_problems(name) {
        errors.add(CliError::InvalidDomainName {
            name: name.to_owned(),
            reason,
        });
    }
    errors
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    fn refused(name: &str) -> CliError {
        DomainName::parse(name).expect_err("an invalid domain name")
    }

    #[test]
    fn a_crate_name_is_a_domain_name() {
        assert_eq!(DomainName::parse("shop").expect("valid").as_str(), "shop");
    }

    #[test]
    fn hyphens_are_spelled_as_underscores() {
        assert_eq!(
            DomainName::parse("my-shop").expect("valid").as_str(),
            "my_shop"
        );
    }

    #[test]
    fn a_refused_name_is_a_validation_failure() {
        let error = refused("1bad");
        assert!(matches!(error, CliError::Validation(_)), "{error:?}");
        assert_eq!(error.error_code(), "CLI_004");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn a_refused_name_is_reported_as_a_domain_name() {
        let error = refused("1bad");
        let CliError::Validation(errors) = &error else {
            panic!("not a validation failure: {error:?}");
        };
        let text = format!("{errors:?}");
        assert!(text.contains("CLI_085"), "{text}");
        assert!(!text.contains("CLI_002"), "{text}");
    }

    #[test]
    fn a_leading_digit_is_refused() {
        let text = format!("{:?}", refused("1bad"));
        assert!(
            text.contains("name must start with a letter or underscore"),
            "{text}"
        );
    }

    #[test]
    fn a_space_is_refused() {
        let text = format!("{:?}", refused("has space"));
        assert!(text.contains("invalid character ' '"), "{text}");
    }

    #[test]
    fn a_reserved_name_is_refused() {
        let text = format!("{:?}", refused("core"));
        assert!(text.contains("this name is reserved"), "{text}");
    }

    #[test]
    fn an_empty_name_is_refused() {
        let text = format!("{:?}", refused(""));
        assert!(text.contains("name cannot be empty"), "{text}");
    }
}
