//! [`CheckedScaffoldFiles`]: a scaffold's files once none of them was found in their way, the one
//! form in which they can be written.

use std::path::Path;

use tracing::instrument;

use super::ScaffoldFiles;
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
        self.files.root()
    }

    /// Writes every file, and never replaces one: a file that exists by the time it is written,
    /// though the check found none, is refused in the same step as the file is created.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) naming a file that
    /// exists, and [`CliError::FileIo`](crate::CliError::FileIo) if a directory or file cannot be
    /// written.
    #[instrument(skip_all, fields(files = self.files.len()))]
    pub(crate) fn write_new(&self) -> CliResult<()> {
        for (path, bytes) in self.files.entries() {
            write_new_file(path, bytes, ExistingFileRefusal::Scaffolded)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::CliError;

    fn two_files(root: &Path) -> ScaffoldFiles {
        let mut files = ScaffoldFiles::under(root);
        files.text(root.join("fun.toml"), "[project]\n");
        files.bytes(root.join("icons").join("icon.png"), &[1, 2, 3]);
        files
    }

    #[test]
    fn a_checked_scaffold_holds_the_root_it_was_built_under() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path().join("acme");
        let checked = two_files(&root)
            .refuse_existing()
            .expect("nothing in the way");
        assert_eq!(checked.root(), root);
    }

    #[test]
    fn write_new_writes_text_and_bytes_with_their_parents() {
        let tmp = TempDir::new().expect("temp dir");

        two_files(tmp.path())
            .refuse_existing()
            .expect("nothing in the way")
            .write_new()
            .expect("written");

        assert_eq!(
            fs::read_to_string(tmp.path().join("fun.toml")).expect("read fun.toml"),
            "[project]\n"
        );
        assert_eq!(
            fs::read(tmp.path().join("icons").join("icon.png")).expect("read the icon"),
            [1, 2, 3]
        );
    }

    #[test]
    fn write_new_never_replaces_a_file_made_after_the_check() {
        let tmp = TempDir::new().expect("temp dir");
        let checked = two_files(tmp.path())
            .refuse_existing()
            .expect("nothing in the way yet");
        let existing = tmp.path().join("fun.toml");
        fs::write(&existing, "# mine\n").expect("write fun.toml");

        let err = checked
            .write_new()
            .expect_err("an existing file is refused");

        assert!(
            matches!(err, CliError::ScaffoldFilesExist { .. }),
            "{err:?}"
        );
        assert_eq!(
            fs::read_to_string(&existing).expect("read fun.toml"),
            "# mine\n"
        );
    }
}
