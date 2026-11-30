//! [`git`]: git's answer in a directory, read from that directory's repository alone.

use std::path::Path;

use crate::helpers::git_command;
use crate::{CliError, CliResult};

/// Git's trimmed output for `args` in `directory`, with a hook's `GIT_DIR` and kin cleared.
///
/// # Errors
/// [`CliError::CommandFailed`] when git cannot run or exits non-zero.
pub(crate) fn git(directory: &Path, args: &[&str]) -> CliResult<String> {
    let output = git_command(directory)
        .args(args)
        .output()
        .map_err(|e| CliError::Io {
            path: "git".to_owned(),
            reason: e.to_string(),
        })?;
    if !output.status.success() {
        return Err(CliError::CommandFailed {
            code: output.status.code().unwrap_or(1),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
