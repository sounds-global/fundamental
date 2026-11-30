//! [`ProjectFiles`]: every file of the project `fun new` scaffolds, under the project's root.

use std::path::{Path, PathBuf};
use std::process::Output;

use tracing::{info, instrument, warn};

use super::ProjectPlan;
use super::app_crate_files::app_crate_files;
use super::domain_crate_files::domain_crate_files;
use super::scaffold_files::ScaffoldFiles;
use super::templates::{
    clippy_toml, fun_toml, gitignore, nextest_toml, readme, workspace_cargo_toml,
};
use crate::CliResult;
use crate::helpers::{WorkspaceManifest, git_command};

/// The files of the project a [`ProjectPlan`] describes, held with the root they go under, so the
/// check that none of them exists and the write that follows read one root.
///
/// The files are the workspace's own, the scaffolded domain crate's and, with surfaces, the app
/// crate's.
#[derive(Debug)]
pub(crate) struct ProjectFiles {
    root: PathBuf,
    files: ScaffoldFiles,
}

impl ProjectFiles {
    /// Every file of the project `plan` describes, under its path.
    #[must_use]
    pub(crate) fn of(plan: &ProjectPlan) -> Self {
        let root = plan.path.as_path();
        let mut files = ScaffoldFiles::default();

        files.text(root.join("fun.toml"), fun_toml(plan));
        files.text(WorkspaceManifest::path_in(root), workspace_cargo_toml(plan));
        files.text(root.join("clippy.toml"), clippy_toml());
        files.text(root.join(".gitignore"), gitignore());
        files.text(root.join(".config").join("nextest.toml"), nextest_toml());
        files.text(root.join("README.md"), readme(plan));

        domain_crate_files(plan, root, &mut files);

        if plan.has_app() {
            app_crate_files(plan, &root.join("apps").join(&plan.app_name), &mut files);
        }
        Self {
            root: root.to_path_buf(),
            files,
        }
    }

    /// Refuses, naming every file that already exists, before anything is written. A root that
    /// exists but is no directory is itself the file in the way.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) naming each existing
    /// file, and [`CliError::FileIo`](crate::CliError::FileIo) when whether a file exists cannot be
    /// told.
    pub(crate) fn refuse_existing(&self) -> CliResult<()> {
        self.files.refuse_existing(&self.root)
    }

    /// Writes every file, never replacing one that exists, then makes the project a git
    /// repository unless it is inside one already. A missing or failing `git` is logged and
    /// skipped: the project is usable without it.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) if a file exists by
    /// the time it is written, and [`CliError::FileIo`](crate::CliError::FileIo) if any directory
    /// or file cannot be written.
    #[instrument(skip_all, fields(root = %self.root.display()))]
    pub(crate) fn write(&self) -> CliResult<()> {
        self.files.write_new()?;
        init_git(&self.root);
        Ok(())
    }
}

/// What git said in a failed run, as a log field: its stderr, trimmed.
fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

/// Makes `root` a git repository unless it is inside a git work tree already, so an existing
/// repository, its `.git` and its history are left as they are and no repository is nested in
/// another.
#[instrument(skip_all, fields(root = %root.display()))]
fn init_git(root: &Path) {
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
fn needs_a_repository(root: &Path) -> bool {
    let output = git_command(root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .env("LC_ALL", "C")
        .output();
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
fn run_git_init(root: &Path) {
    match git_command(root).arg("init").output() {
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
