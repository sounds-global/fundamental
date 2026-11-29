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
