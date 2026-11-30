//! [`CheckedScaffoldFiles`]: a scaffold's files once none of them was found in their way, the one
//! form in which they can be written.

use std::path::Path;

use tracing::instrument;

use super::{Contents, ScaffoldFiles};
use crate::CliResult;
use crate::helpers::{ExistingFileRefusal, write_new_file};

/// The files of a scaffold that [`ScaffoldFiles::refuse_existing`] found none of in their way.
///
/// Only that check makes one, so a scaffold is written only after its files were checked, and a
/// forgotten check is a compile error rather than a half-written scaffold. A plain
/// [`ScaffoldFiles`] has no way to be written.
#[derive(Debug)]
pub(crate) struct CheckedScaffoldFiles {
    files: ScaffoldFiles,
}

impl CheckedScaffoldFiles {
    /// `files`, which the caller, [`ScaffoldFiles::refuse_existing`], found none of in their way.
    pub(super) fn new(files: ScaffoldFiles) -> Self {
        Self { files }
    }

    /// The root the scaffold's files go under.
    #[must_use]
    pub(crate) fn root(&self) -> &Path {
        &self.files.root
    }

    /// Writes every file, and never replaces one: a file that exists by the time it is written,
    /// though the check found none, is refused in the same step as the file is created.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) naming a file that
    /// exists, and [`CliError::FileIo`](crate::CliError::FileIo) if a directory or file cannot be
    /// written.
    #[instrument(skip_all, fields(files = self.files.files.len()))]
    pub(crate) fn write_new(&self) -> CliResult<()> {
        for file in &self.files.files {
            let bytes = match &file.contents {
                Contents::Text(text) => text.as_bytes(),
                Contents::Bytes(bytes) => bytes,
            };
            write_new_file(&file.path, bytes, ExistingFileRefusal::Scaffolded)?;
        }
        Ok(())
    }
}
