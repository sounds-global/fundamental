//! [`git`]: git's answer in a directory, read from that directory's repository alone.

use std::path::Path;
use std::process::Command;

use tracing::{debug, instrument};

use crate::helpers::git_command;
use crate::{CliError, CliResult};

/// Git's trimmed output for `args` in `directory`, with a hook's `GIT_DIR` and kin cleared.
///
/// # Errors
/// [`CliError::CommandSpawn`] when git cannot be started; [`CliError::CommandFailed`] when it
/// exits non-zero.
#[instrument(skip(directory), fields(directory = %directory.display()))]
pub(crate) fn git(directory: &Path, args: &[&str]) -> CliResult<String> {
    answer_of("git", git_command(directory).args(args))
}

/// The trimmed standard output of `command`, the program `bin`.
fn answer_of(bin: &str, command: &mut Command) -> CliResult<String> {
    let output = command
        .output()
        .map_err(|source| CliError::command_spawn(bin, source))?;
    if !output.status.success() {
        let code = output.status.code().unwrap_or(1);
        debug!(
            bin,
            code,
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "the program exited non-zero"
        );
        return Err(CliError::CommandFailed { code });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;

    use fundamental::Error as _;

    use super::*;

    #[test]
    fn a_git_that_cannot_start_names_git_and_keeps_its_cause() {
        let err = answer_of("git", &mut Command::new("fun-test-no-such-git"))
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

    #[test]
    fn git_outside_a_repository_is_a_failed_command() {
        let tmp = tempfile::tempdir().expect("a directory");
        let err = git(tmp.path(), &["rev-parse", "--show-toplevel"])
            .expect_err("a bare temporary directory is in no repository");
        assert!(matches!(err, CliError::CommandFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_033");
    }

    #[test]
    fn git_answers_trimmed() {
        let answer = git(Path::new(env!("CARGO_MANIFEST_DIR")), &["--version"]).expect("git runs");
        assert!(answer.starts_with("git version"), "{answer:?}");
        assert!(!answer.ends_with('\n'), "{answer:?}");
    }
}
