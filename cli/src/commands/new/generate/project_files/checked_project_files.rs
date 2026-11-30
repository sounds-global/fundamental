//! [`CheckedProjectFiles`]: a project's files once none of them was found in their way, the one
//! form in which they can be written.

use tracing::instrument;

use crate::CliResult;
use crate::commands::new::generate::scaffold_files::CheckedScaffoldFiles;
use crate::helpers::init_git;

/// The files of a project that
/// [`ProjectFiles::refuse_existing`](super::ProjectFiles::refuse_existing) found none of in
/// their way.
///
/// Only that check makes one, so a project is written only after its files were checked. A plain
/// [`ProjectFiles`](super::ProjectFiles) has no way to be written.
#[derive(Debug)]
pub(crate) struct CheckedProjectFiles {
    files: CheckedScaffoldFiles,
}

impl CheckedProjectFiles {
    /// The project's `files`, which the caller,
    /// [`ProjectFiles::refuse_existing`](super::ProjectFiles::refuse_existing), checked.
    pub(super) fn new(files: CheckedScaffoldFiles) -> Self {
        Self { files }
    }

    /// Writes every file, never replacing one that exists, then makes the project a git
    /// repository unless it is inside one already. A missing or failing `git` is logged and
    /// skipped: the project is usable without it.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) if a file exists by
    /// the time it is written, and [`CliError::FileIo`](crate::CliError::FileIo) if any directory
    /// or file cannot be written.
    #[instrument(skip_all, fields(root = %self.files.root().display()))]
    pub(crate) fn write(&self) -> CliResult<()> {
        self.files.write_new()?;
        init_git(self.files.root());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::super::{ProjectFiles, ProjectPlan};
    use super::*;
    use crate::CliError;
    use crate::helpers::{AppDomains, DomainCrate, DomainName};

    fn checked(root: &Path) -> CheckedProjectFiles {
        let domain = DomainName::parse("acme").expect("a valid domain name");
        let plan = ProjectPlan::new(
            "acme",
            root.to_path_buf(),
            &[],
            AppDomains::one(DomainCrate::scaffolded(&domain)),
        );
        ProjectFiles::of(&plan)
            .refuse_existing()
            .expect("nothing in the way")
    }

    #[test]
    fn write_writes_the_project_and_makes_it_a_repository() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path().join("acme");

        checked(&root).write().expect("written");

        assert!(root.join("fun.toml").is_file());
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join(".git").is_dir());
    }

    #[test]
    fn write_refuses_a_file_made_after_the_check() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path().join("acme");
        let checked = checked(&root);
        fs::create_dir(&root).expect("create the root");
        let existing = root.join("fun.toml");
        fs::write(&existing, "# mine\n").expect("write fun.toml");

        let err = checked.write().expect_err("an existing file is refused");

        assert!(
            matches!(err, CliError::ScaffoldFilesExist { .. }),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_105");
        assert_eq!(
            fs::read_to_string(&existing).expect("read fun.toml"),
            "# mine\n"
        );
        assert!(!root.join(".git").exists());
    }
}
