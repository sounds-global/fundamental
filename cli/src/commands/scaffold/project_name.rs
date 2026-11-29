//! Validation of project and app names as Rust crate names ([`ProjectName`]).

use fundamental::Validate;
use fundamental::core::validate::{ValidationErrors, ValidationResult};

use crate::CliError;
use crate::helpers::crate_name_problems;

#[derive(Validate)]
pub(crate) struct ProjectName {
    #[validate(custom = "validate_project_name")]
    value: String,
}

impl ProjectName {
    pub(crate) fn new<S: Into<String>>(name: S) -> Self {
        Self { value: name.into() }
    }
}

fn validate_project_name(name: &str) -> ValidationResult<()> {
    let mut errs = ValidationErrors::new();
    for reason in crate_name_problems(name) {
        errs.add(CliError::InvalidProjectName {
            name: name.to_string(),
            reason,
        });
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    /// What validating `name` refuses, as the CLI's error.
    fn refused(name: &str) -> CliError {
        ProjectName::new(name)
            .validate()
            .expect_err("an invalid name")
            .into()
    }

    #[test]
    fn a_crate_name_is_a_project_name() {
        assert!(ProjectName::new("my-app").validate().is_ok());
    }

    #[test]
    fn an_empty_name_is_refused_as_a_validation_failure() {
        let error = refused("");
        assert!(matches!(error, CliError::Validation(_)), "{error:?}");
    }

    #[test]
    fn an_empty_name_is_refused_under_the_validation_code() {
        assert_eq!(refused("").error_code(), "CLI_004");
    }

    #[test]
    fn an_empty_name_is_a_bad_request() {
        assert_eq!(refused("").http_status_code(), 400);
    }

    #[test]
    fn an_empty_name_is_refused_for_being_empty() {
        let CliError::Validation(errors) = refused("") else {
            panic!("not a validation failure");
        };
        let [broken] = errors.errors() else {
            panic!("not one broken rule: {errors:?}");
        };
        assert_eq!(
            (broken.code.as_str(), broken.message.as_str()),
            ("CLI_002", "Invalid project name: name cannot be empty")
        );
    }

    #[test]
    fn a_name_that_starts_with_a_digit_is_refused() {
        let error = refused("1bad");
        assert!(matches!(error, CliError::Validation(_)), "{error:?}");
    }
}
