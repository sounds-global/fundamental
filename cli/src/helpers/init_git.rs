//! [`init_git`]: makes a directory a git repository unless it is inside one already.

use std::path::Path;
use std::process::Output;

use tracing::{info, instrument, warn};

use super::{capture_program, git_command};

/// Makes `root` a git repository unless it is inside a git work tree already, so an existing
/// repository, its `.git` and its history are left as they are and no repository is nested in
/// another. A missing or failing `git` is logged and skipped: the caller goes on without a
/// repository.
#[instrument(skip_all, fields(root = %root.display()))]
pub(crate) fn init_git(root: &Path) {
    if needs_a_repository(root) {
        run_git_init(root);
    }
}

/// Whether `root` should be made a git repository: it is in no git repository, or in a git
/// directory that is no work tree. When git is missing, or cannot tell, the answer is no, so a
/// repository is never nested in one git declined to read; each answer is logged with what chose
/// it.
///
/// Git runs with `LC_ALL=C`, so "not a git repository" is read from its stderr in English
/// whatever the user's language.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
#[instrument(skip_all, fields(root = %root.display()))]
fn needs_a_repository(root: &Path) -> bool {
    let output = capture_program(
        "git",
        git_command(root)
            .args(["rev-parse", "--is-inside-work-tree"])
            .env("LC_ALL", "C"),
    );
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            warn!(path = %root.display(), %error, "git not available; skipping repository init");
            return false;
        }
    };
    if output.status.success() {
        let inside = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if inside == "true" {
            info!(
                path = %root.display(),
                "git init skipped: the project is inside a git work tree already"
            );
            return false;
        }
        info!(path = %root.display(), %inside, "the project is in a git directory, not a work tree; running git init");
        return true;
    }
    let stderr = stderr_of(&output);
    if stderr.contains("not a git repository") {
        info!(path = %root.display(), status = %output.status, %stderr, "the project is in no git repository; running git init");
        return true;
    }
    warn!(
        path = %root.display(),
        status = %output.status,
        %stderr,
        "git could not tell whether the project is inside a git work tree; skipping git init"
    );
    false
}

/// Runs `git init` in `root`, logging git's stderr when it fails.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
#[instrument(skip_all, fields(root = %root.display()))]
fn run_git_init(root: &Path) {
    match capture_program("git", git_command(root).arg("init")) {
        Ok(output) if output.status.success() => {
            info!(path = %root.display(), "git init ran: the project is a new git repository");
        }
        Ok(output) => {
            let stderr = stderr_of(&output);
            warn!(path = %root.display(), status = %output.status, %stderr, "git init failed; skipping");
        }
        Err(error) => {
            warn!(path = %root.display(), %error, "git not available; skipping repository init");
        }
    }
}

/// What git said in a failed run, as a log field: its stderr, trimmed.
fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    #[test]
    fn a_folder_in_no_repository_is_made_one() {
        let tmp = TempDir::new().expect("temp dir");
        init_git(tmp.path());
        assert!(tmp.path().join(".git").is_dir());
    }

    #[test]
    fn the_repository_check_logs_under_its_own_span() {
        let tmp = TempDir::new().expect("temp dir");
        let ((), logs) = logged(|| init_git(tmp.path()));
        let root = format!("root={}", tmp.path().display());
        assert!(
            logs.contains("needs_a_repository") && logs.contains(&root),
            "{logs}"
        );
    }

    #[test]
    fn git_init_logs_under_its_own_span() {
        let tmp = TempDir::new().expect("temp dir");
        let ((), logs) = logged(|| init_git(tmp.path()));
        assert!(
            logs.lines()
                .any(|line| line.contains("run_git_init") && line.contains("git init ran")),
            "{logs}"
        );
    }

    #[test]
    fn a_folder_inside_a_work_tree_is_left_alone() {
        let tmp = TempDir::new().expect("temp dir");
        init_git(tmp.path());
        let inner = tmp.path().join("inner");
        fs::create_dir(&inner).expect("inner folder");

        let ((), logs) = logged(|| init_git(&inner));

        assert!(!inner.join(".git").exists());
        assert!(
            logs.contains("git init skipped: the project is inside a git work tree already"),
            "{logs}"
        );
    }
}
