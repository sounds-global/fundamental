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

/// The crate-name rules `name` breaks, gathered into the one failure [`DomainName::parse`] returns.
fn rules_broken(name: &str) -> ValidationErrors {
    let mut errors = ValidationErrors::new();
    for refusal in refusals(name) {
        errors.add(refusal);
    }
    errors
}

/// One [`CliError::InvalidDomainName`] for each crate-name rule `name` breaks.
fn refusals(name: &str) -> Vec<CliError> {
    crate_name_problems(name)
        .into_iter()
        .map(|reason| CliError::InvalidDomainName {
            name: name.to_owned(),
            reason,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use fundamental::core::validate::ValidationError;

    use super::*;

    /// The one refusal of `name`, as the variant this module raises.
    fn refusal(name: &str) -> CliError {
        let mut refusals = refusals(name);
        assert_eq!(refusals.len(), 1, "{refusals:?}");
        refusals.remove(0)
    }

    /// The one rule `name` broke, as the validation failure of [`DomainName::parse`] reports it.
    fn reported(name: &str) -> ValidationError {
        let error = DomainName::parse(name).expect_err("an invalid domain name");
        let CliError::Validation(errors) = error else {
            panic!("not a validation failure: {error:?}");
        };
        let [broken] = errors.errors() else {
            panic!("not one broken rule: {errors:?}");
        };
        broken.clone()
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
        let error = DomainName::parse("1bad").expect_err("an invalid domain name");
        assert!(matches!(error, CliError::Validation(_)), "{error:?}");
        assert_eq!(error.error_code(), "CLI_004");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn a_broken_rule_is_an_invalid_domain_name_holding_the_name_and_the_reason() {
        let error = refusal("1bad");
        assert!(
            matches!(
                &error,
                CliError::InvalidDomainName { name, reason }
                    if name == "1bad" && reason == "name must start with a letter or underscore"
            ),
            "{error:?}"
        );
    }

    #[test]
    fn an_invalid_domain_name_has_its_own_code() {
        assert_eq!(refusal("1bad").error_code(), "CLI_086");
    }

    #[test]
    fn an_invalid_domain_name_is_a_bad_request() {
        assert_eq!(refusal("1bad").http_status_code(), 400);
    }

    #[test]
    fn a_refused_name_is_reported_under_the_domain_name_code() {
        assert_eq!(reported("1bad").code, "CLI_086");
    }

    #[test]
    fn a_leading_digit_is_refused() {
        assert_eq!(
            reported("1bad").message,
            "Invalid domain name: name must start with a letter or underscore"
        );
    }

    #[test]
    fn a_space_is_refused() {
        let broken = reported("has space");
        assert!(
            broken.message.contains("invalid character ' '"),
            "{broken:?}"
        );
    }

    #[test]
    fn a_reserved_name_is_refused() {
        let broken = reported("core");
        assert!(
            broken.message.contains("this name is reserved"),
            "{broken:?}"
        );
    }

    #[test]
    fn an_empty_name_is_refused() {
        let broken = reported("");
        assert!(
            broken.message.contains("name cannot be empty"),
            "{broken:?}"
        );
    }
}
