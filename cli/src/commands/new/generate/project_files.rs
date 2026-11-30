//! [`ProjectFiles`]: every file of the project `fun new` scaffolds, under the project's root.

use std::path::PathBuf;

use tracing::instrument;

use super::ProjectPlan;
use super::app_crate_files::app_crate_files;
use super::domain_crate_files::domain_crate_files;
use super::scaffold_files::ScaffoldFiles;
use super::templates::{
    clippy_toml, fun_toml, gitignore, nextest_toml, readme, workspace_cargo_toml,
};
use crate::CliResult;
use crate::helpers::{WorkspaceManifest, init_git};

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
