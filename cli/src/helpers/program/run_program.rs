//! [`run_program`]: start a program and wait for its exit status.

use std::process::{Command, ExitStatus};

use tracing::{debug, instrument};

use crate::{CliError, CliResult};

/// Runs `command`, the program called `label` in errors and logs (such as `cargo build`), and
/// waits for it to end, returning how it ended for the caller to map.
///
/// A non-zero exit is not an error here: it is logged at `debug!` with its code, and each caller
/// maps it to the variant of its own command.
///
/// # Errors
/// [`CliError::CommandSpawn`] with the I/O error as its cause when the program cannot be started.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(
    skip(command),
    fields(
        program = ?command.get_program(),
        args = ?command.get_args().collect::<Vec<_>>(),
    )
)]
pub(crate) fn run_program(label: &str, command: &mut Command) -> CliResult<ExitStatus> {
    let status = command
        .status()
        .map_err(|source| CliError::command_spawn(label, source))?;
    if !status.success() {
        debug!(code = ?status.code(), "the program exited non-zero");
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;

    use fundamental::Error as _;

    use super::*;
    use crate::helpers::logged;
    use crate::helpers::program::MISSING_PROGRAM;

    #[test]
    fn a_program_that_cannot_start_names_the_label_and_keeps_its_cause() {
        let err = run_program("cargo build", &mut Command::new(MISSING_PROGRAM))
            .expect_err("a missing program cannot start");
        assert!(
            matches!(&err, CliError::CommandSpawn { bin, .. } if bin == "cargo build"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_032");
        let cause = err
            .source()
            .and_then(|cause| cause.downcast_ref::<io::Error>());
        assert!(
            cause.is_some_and(|cause| cause.kind() == io::ErrorKind::NotFound),
            "{err:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_exits_non_zero_returns_its_code_and_logs_it() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 3"]);
        let (status, logs) = logged(|| run_program("sh", &mut command));
        let status = status.expect("it starts");
        assert_eq!(status.code(), Some(3));
        assert!(logs.contains("the program exited non-zero"), "{logs}");
        assert!(logs.contains("code=Some(3)"), "{logs}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_succeeds_returns_a_zero_status_under_a_span_naming_it() {
        let (status, logs) = logged(|| run_program("true", &mut Command::new("true")));
        assert!(status.expect("it starts").success());
        assert!(logs.contains("run_program"), "{logs}");
        assert!(logs.contains("label=\"true\""), "{logs}");
        assert!(logs.contains("program=\"true\""), "{logs}");
        assert!(!logs.contains("exited non-zero"), "{logs}");
    }

    #[cfg(unix)]
    #[test]
    fn the_span_carries_the_arguments() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        let (_, logs) = logged(|| run_program("sh", &mut command));
        assert!(logs.contains("args=[\"-c\", \"exit 0\"]"), "{logs}");
    }
}
