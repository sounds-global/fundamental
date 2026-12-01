//! [`capture_program`]: start a program and capture its output.

use std::process::{Command, Output};

use tracing::{debug, instrument};

use crate::{CliError, CliResult};

/// Runs `command`, the program called `label` in errors and logs (such as `git`), and waits for
/// it to end, returning its status and what it wrote for the caller to map.
///
/// A non-zero exit is not an error here: it is logged at `debug!` with its code and standard
/// error, and each caller maps it to the variant of its own command.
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
pub(crate) fn capture_program(label: &str, command: &mut Command) -> CliResult<Output> {
    let output = command
        .output()
        .map_err(|source| CliError::command_spawn(label, source))?;
    if !output.status.success() {
        debug!(
            code = ?output.status.code(),
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "the program exited non-zero"
        );
    }
    Ok(output)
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
        let err = capture_program("git", &mut Command::new(MISSING_PROGRAM))
            .expect_err("a missing program cannot start");
        assert!(
            matches!(&err, CliError::CommandSpawn { bin, .. } if bin == "git"),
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
    fn a_program_that_exits_non_zero_returns_its_code_and_output_and_logs_both() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo out; echo no manifest >&2; exit 3"]);
        let (output, logs) = logged(|| capture_program("sh", &mut command));
        let output = output.expect("it starts");
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stdout, b"out\n");
        assert!(logs.contains("the program exited non-zero"), "{logs}");
        assert!(logs.contains("code=Some(3)"), "{logs}");
        assert!(logs.contains("stderr=no manifest"), "{logs}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_succeeds_returns_its_output_under_a_span_naming_it() {
        let mut command = Command::new("echo");
        command.arg("hello");
        let (output, logs) = logged(|| capture_program("echo", &mut command));
        let output = output.expect("it starts");
        assert!(output.status.success());
        assert_eq!(output.stdout, b"hello\n");
        assert!(logs.contains("capture_program"), "{logs}");
        assert!(logs.contains("label=\"echo\""), "{logs}");
        assert!(logs.contains("args=[\"hello\"]"), "{logs}");
        assert!(!logs.contains("exited non-zero"), "{logs}");
    }
}
