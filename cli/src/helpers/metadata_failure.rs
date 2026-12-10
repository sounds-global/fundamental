//! [`MetadataFailure`]: why `cargo metadata` gave no answer.

use serde_json::Error as JsonError;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::CliError;

/// Why `cargo metadata` gave no answer.
///
/// The helpers only report it: each failure was logged at `debug!` where it happened, and the
/// caller that handles it logs it once, with its `source` chain, or returns the [`CliError`] it
/// makes of it.
#[derive(Debug)]
pub(crate) enum MetadataFailure {
    /// `cargo` could not be started: the [`CliError::CommandSpawn`] that says why.
    CouldNotStart(CliError),
    /// `cargo metadata` ran and exited non-zero.
    Exited {
        /// Its exit code; `None` when a signal ended it.
        code: Option<i32>,
        /// What it wrote to standard error, trimmed.
        stderr: String,
    },
    /// `cargo metadata` exited zero and answered something that is not JSON.
    NotJson(JsonError),
}

impl MetadataFailure {
    /// The [`CliError`] for this failure: [`CliError::CommandSpawn`] when cargo could not start,
    /// otherwise what `after_start` makes of it, so each command keeps its own code.
    pub(crate) fn into_cli_error(self, after_start: impl FnOnce(Self) -> CliError) -> CliError {
        match self {
            Self::CouldNotStart(error) => error,
            other => after_start(other),
        }
    }
}

impl Display for MetadataFailure {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CouldNotStart(error) => write!(f, "cargo metadata could not be started: {error}"),
            Self::Exited {
                code: Some(code),
                stderr,
            } => write!(f, "cargo metadata failed (exit code {code}): {stderr}"),
            Self::Exited { code: None, stderr } => {
                write!(f, "cargo metadata failed (ended by a signal): {stderr}")
            }
            Self::NotJson(error) => write!(f, "cargo metadata is unreadable: {error}"),
        }
    }
}

impl Error for MetadataFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CouldNotStart(error) => Some(error),
            Self::NotJson(error) => Some(error),
            Self::Exited { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::helpers::program::{MISSING_PROGRAM, run_program};

    /// The start failure `read_metadata` meets when cargo is missing.
    fn missing_cargo() -> CliError {
        run_program("cargo metadata", &mut Command::new(MISSING_PROGRAM))
            .expect_err("a missing program cannot start")
    }

    #[test]
    fn a_start_failure_is_a_command_spawn_whatever_the_command_does_after_it() {
        let error = MetadataFailure::CouldNotStart(missing_cargo())
            .into_cli_error(|_| panic!("a start failure is not an after-start one"));
        assert!(
            matches!(&error, CliError::CommandSpawn { bin, .. } if bin == "cargo metadata"),
            "{error:?}"
        );
    }

    #[test]
    fn a_failure_after_the_start_is_left_to_the_commands_own_mapping() {
        let failure = MetadataFailure::Exited {
            code: Some(1),
            stderr: "boom".to_owned(),
        };
        let error = failure.into_cli_error(|failure| CliError::TestsDidNotRun {
            reason: failure.to_string(),
        });
        assert!(
            matches!(&error, CliError::TestsDidNotRun { reason } if reason.contains("boom")),
            "{error:?}"
        );
    }

    #[test]
    fn an_exit_is_worded_with_its_code_and_standard_error() {
        let failure = MetadataFailure::Exited {
            code: Some(101),
            stderr: "no manifest".to_owned(),
        };
        assert_eq!(
            failure.to_string(),
            "cargo metadata failed (exit code 101): no manifest"
        );
    }

    #[test]
    fn an_exit_with_no_code_is_worded_as_ended_by_a_signal() {
        let failure = MetadataFailure::Exited {
            code: None,
            stderr: "killed".to_owned(),
        };
        assert_eq!(
            failure.to_string(),
            "cargo metadata failed (ended by a signal): killed"
        );
    }

    #[test]
    fn an_answer_that_is_not_json_is_worded_as_unreadable() {
        let parse = serde_json::from_str::<serde_json::Value>("not json").expect_err("not JSON");
        let failure = MetadataFailure::NotJson(parse);
        assert!(
            failure
                .to_string()
                .starts_with("cargo metadata is unreadable: "),
            "{failure}"
        );
    }

    #[test]
    fn a_start_failure_and_a_parse_failure_keep_their_causes_and_an_exit_has_none() {
        let parse = serde_json::from_str::<serde_json::Value>("not json").expect_err("not JSON");
        let exited = MetadataFailure::Exited {
            code: None,
            stderr: String::new(),
        };
        assert!(
            MetadataFailure::CouldNotStart(missing_cargo())
                .source()
                .is_some_and(|cause| cause.is::<CliError>())
        );
        assert!(
            MetadataFailure::NotJson(parse)
                .source()
                .is_some_and(|cause| cause.is::<JsonError>())
        );
        assert!(exited.source().is_none());
    }
}
