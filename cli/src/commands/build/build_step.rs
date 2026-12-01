//! [`build_step`]: one program a build runs, to its end.

use std::process::Command;

use tracing::instrument;

use crate::{CliError, CliResult};

/// Runs `command`, the build step `bin` (such as `cargo build`), and waits for it to end.
///
/// # Errors
/// [`CliError::CommandSpawn`] with the I/O error as its cause when the program cannot be started;
/// [`CliError::BuildFailed`] when it exits non-zero.
#[instrument(skip(command), fields(program = ?command.get_program()))]
pub(crate) fn build_step(bin: &str, command: &mut Command) -> CliResult<()> {
    let status = command
        .status()
        .map_err(|source| CliError::command_spawn(bin, source))?;
    if !status.success() {
        return Err(CliError::BuildFailed {
            code: status.code().unwrap_or(-1),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;

    use fundamental::Error as _;

    use super::*;
    use crate::helpers::logged;

    /// A program name no `PATH` holds.
    const MISSING: &str = "fun-test-no-such-program";

    #[test]
    fn a_build_step_that_cannot_start_names_the_program_and_keeps_its_cause() {
        let err = build_step("cargo build", &mut Command::new(MISSING))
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
    fn a_build_step_that_exits_non_zero_is_a_failed_build() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 3"]);
        let err = build_step("sh", &mut command).expect_err("it exits 3");
        assert!(matches!(err, CliError::BuildFailed { code: 3 }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_026");
    }

    #[cfg(unix)]
    #[test]
    fn a_build_step_that_succeeds_is_done() {
        let (done, logs) = logged(|| build_step("true", &mut Command::new("true")));
        assert!(done.is_ok(), "{done:?}");
        assert!(logs.contains("build_step{bin=\"true\""), "{logs}");
    }
}
