//! [`git_command`]: a git command that reads a directory's own repository alone.

use std::path::Path;
use std::process::Command;

/// The variables through which a git hook, or a git that runs `fun`, points git at another
/// repository; each is cleared so git finds the repository from the directory it runs in.
const REPOSITORY_VARIABLES: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_PREFIX",
];

/// A `git` command that runs in `directory` and reads that directory's repository alone: a
/// hook's `GIT_DIR` and kin are cleared. The caller adds the arguments and runs it, so it keeps
/// git's whole output, its stderr included.
#[must_use]
pub(crate) fn git_command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(directory);
    for variable in REPOSITORY_VARIABLES {
        command.env_remove(variable);
    }
    command
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn the_command_runs_git_in_the_directory() {
        let tmp = TempDir::new().expect("temp dir");
        let command = git_command(tmp.path());
        assert_eq!(command.get_program(), "git");
        assert_eq!(command.get_current_dir(), Some(tmp.path()));
    }

    #[test]
    fn the_command_clears_every_repository_variable() {
        let tmp = TempDir::new().expect("temp dir");
        let command = git_command(tmp.path());
        let cleared = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        let expected = REPOSITORY_VARIABLES.map(OsStr::new);
        assert!(
            expected.iter().all(|variable| cleared.contains(variable)),
            "{cleared:?}"
        );
    }
}
