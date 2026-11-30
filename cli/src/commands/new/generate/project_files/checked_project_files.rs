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
