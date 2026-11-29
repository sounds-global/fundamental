//! [`assert_not_a_table`]: the check a unit test makes that an error is the refusal of a manifest
//! entry that is not a table.

use fundamental::core::Error as _;

use crate::CliError;

/// Assert that `error` is [`CliError::TomlParse`] (`CLI_011`, status 500) whose reason holds
/// `what`.
///
/// # Panics
/// When `error` is another variant, has another code or status, or its reason lacks `what`.
#[track_caller]
pub(crate) fn assert_not_a_table(error: &CliError, what: &str) {
    assert!(
        matches!(error, CliError::TomlParse { reason, .. } if reason.contains(what)),
        "{error:?}"
    );
    assert_eq!(error.error_code(), "CLI_011");
    assert_eq!(error.http_status_code(), 500);
}
