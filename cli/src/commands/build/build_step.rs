//! [`build_step`]: one program a build runs, to its end.

use std::process::Command;

use crate::helpers::run_program;
use crate::{CliError, CliResult};

/// Runs `command`, the build step `bin` (such as `cargo build`), and waits for it to end.
///
/// # Errors
/// [`CliError::CommandSpawn`] with the I/O error as its cause when the program cannot be started;
/// [`CliError::BuildFailed`] when it exits non-zero.
pub(crate) fn build_step(bin: &str, command: &mut Command) -> CliResult<()> {
    let status = run_program(bin, command)?;
    if !status.success() {
        return Err(CliError::BuildFailed {
            code: status.code().unwrap_or(-1),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use fundamental::Error as _;

    use super::*;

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
        let done = build_step("true", &mut Command::new("true"));
        assert!(done.is_ok(), "{done:?}");
    }
}
