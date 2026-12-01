//! [`git`]: git's answer in a directory, read from that directory's repository alone.

use std::path::Path;
use std::process::Command;

use tracing::instrument;

use crate::helpers::{capture_program, git_command};
use crate::{CliError, CliResult};

/// Git's trimmed output for `args` in `directory`, with a hook's `GIT_DIR` and kin cleared.
///
/// # Errors
/// [`CliError::CommandSpawn`] when git cannot be started; [`CliError::CommandFailed`] when it
/// exits non-zero.
#[instrument(skip(directory), fields(directory = %directory.display()))]
pub(crate) fn git(directory: &Path, args: &[&str]) -> CliResult<String> {
    answer_of_git(git_command(directory).args(args))
}

/// The trimmed standard output of `command`, a run of git.
fn answer_of_git(command: &mut Command) -> CliResult<String> {
    let output = capture_program("git", command)?;
    if !output.status.success() {
        return Err(CliError::CommandFailed {
            code: output.status.code().unwrap_or(1),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use fundamental::Error as _;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn git_outside_a_repository_is_a_failed_command() {
        let tmp = tempdir().expect("a directory");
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
