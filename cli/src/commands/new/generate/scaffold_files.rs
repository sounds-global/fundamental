//! [`ScaffoldFiles`]: every file a scaffold writes, gathered before any of them is written.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use crate::helpers::{ExistingFileRefusal, write_new_file};
use crate::{CliError, CliResult};

/// The files a scaffold writes under its root, each with its contents, in the order they are
/// written.
///
/// The root is held with the files, so the check that none of them exists and the write that
/// follows read the one root the scaffold was built under. Gathering them first lets `fun new`, `fun add app` and `fun add surface native` check every
/// target before they write any, so a scaffold that would meet one of its files already there is
/// refused whole rather than half written. Every scaffold writes through [`Self::write_new`], so
/// none ever replaces a file.
#[derive(Debug)]
pub(crate) struct ScaffoldFiles {
    root: PathBuf,
    files: Vec<ScaffoldFile>,
}

/// One file of a [`ScaffoldFiles`]: where it goes and what it holds.
#[derive(Debug)]
struct ScaffoldFile {
    path: PathBuf,
    contents: Contents,
}

/// A scaffold file's contents: generated text, or a bundled binary such as an icon.
#[derive(Debug)]
enum Contents {
    Text(String),
    Bytes(&'static [u8]),
}

impl ScaffoldFiles {
    /// An empty scaffold whose files go under `root`.
    #[must_use]
    pub(crate) fn under(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            files: Vec::new(),
        }
    }

    /// The root the scaffold's files go under.
    #[must_use]
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Adds the text file at `path`.
    pub(crate) fn text(&mut self, path: PathBuf, contents: impl Into<String>) {
        self.files.push(ScaffoldFile {
            path,
            contents: Contents::Text(contents.into()),
        });
    }

    /// Adds the binary file at `path`.
    pub(crate) fn bytes(&mut self, path: PathBuf, bytes: &'static [u8]) {
        self.files.push(ScaffoldFile {
            path,
            contents: Contents::Bytes(bytes),
        });
    }

    /// Refuses, naming every file that already exists under the root, before anything is
    /// written. A root that exists but is no directory is itself the file in the way.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`] naming each existing file, and [`CliError::FileIo`] when
    /// whether a file exists cannot be told.
    #[instrument(skip(self), fields(root = %self.root.display(), files = self.files.len()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn refuse_existing(&self) -> CliResult<()> {
        let root = self.root.as_path();
        let root_exists = root.try_exists().map_err(|e| CliError::file_io(root, e))?;
        if root_exists && !root.is_dir() {
            debug!("the target exists and is no directory");
            return Err(CliError::scaffold_files_exist([root]));
        }
        let existing = self.existing()?;
        if existing.is_empty() {
            debug!(root_exists, "none of the scaffold's files exists yet");
            return Ok(());
        }
        debug!(existing = existing.len(), "scaffold files already exist");
        Err(CliError::scaffold_files_exist(existing))
    }

    /// Writes every file, and never replaces one: a file that exists by the time it is written
    /// is refused, in the same step as the file is created.
    ///
    /// # Errors
    /// [`CliError::ScaffoldFilesExist`] naming a file that exists, and [`CliError::FileIo`] if a
    /// directory or file cannot be written.
    #[instrument(skip_all, fields(files = self.files.len()))]
    pub(crate) fn write_new(&self) -> CliResult<()> {
        for file in &self.files {
            let bytes = match &file.contents {
                Contents::Text(text) => text.as_bytes(),
                Contents::Bytes(bytes) => bytes,
            };
            write_new_file(&file.path, bytes, ExistingFileRefusal::Scaffolded)?;
        }
        Ok(())
    }

    /// The files in the scaffold's way, in the order the files are written: each that exists
    /// already, and each regular file that stands where one of their directories goes.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when whether a file exists cannot be told.
    fn existing(&self) -> CliResult<Vec<&Path>> {
        let mut existing = Vec::new();
        for file in &self.files {
            let path = file.path.as_path();
            let in_the_way = match path.try_exists() {
                Ok(true) => Some(path),
                Ok(false) => None,
                Err(error) if error.kind() == ErrorKind::NotADirectory => Some(
                    path.ancestors()
                        .skip(1)
                        .find(|ancestor| ancestor.is_file())
                        .ok_or_else(|| CliError::file_io(path, error))?,
                ),
                Err(error) => return Err(CliError::file_io(path, error)),
            };
            if let Some(in_the_way) = in_the_way
                && !existing.contains(&in_the_way)
            {
                existing.push(in_the_way);
            }
        }
        Ok(existing)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    fn two_files(root: &Path) -> ScaffoldFiles {
        let mut files = ScaffoldFiles::under(root);
        files.text(root.join("fun.toml"), "[project]\n");
        files.bytes(root.join("icons").join("icon.png"), &[1, 2, 3]);
        files
    }

    #[test]
    fn a_scaffold_holds_the_root_it_was_built_under() {
        let root = Path::new("/work/acme");
        assert_eq!(two_files(root).root(), root);
    }

    #[test]
    fn a_missing_root_has_nothing_in_the_way() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path().join("acme");
        assert!(two_files(&root).refuse_existing().is_ok());
    }

    #[test]
    fn an_empty_root_has_nothing_in_the_way() {
        let tmp = TempDir::new().expect("temp dir");
        assert!(two_files(tmp.path()).refuse_existing().is_ok());
    }

    #[test]
    fn every_existing_file_is_named_as_one_conflict() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path();
        fs::write(root.join("fun.toml"), "# mine\n").expect("write fun.toml");
        fs::create_dir(root.join("icons")).expect("create icons");
        fs::write(root.join("icons").join("icon.png"), "mine").expect("write the icon");

        let err = two_files(root)
            .refuse_existing()
            .expect_err("existing files are refused");

        assert!(
            matches!(&err, CliError::ScaffoldFilesExist { files }
                if *files == [root.join("fun.toml"), root.join("icons").join("icon.png")]),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_105");
        assert_eq!(err.http_status_code(), 409);
    }

    #[test]
    fn a_file_where_a_directory_goes_is_named_once() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path();
        fs::write(root.join("icons"), "a file where a directory goes\n").expect("write icons");
        let mut files = two_files(root);
        files.text(root.join("icons").join("icon.ico"), "ico");

        let err = files
            .refuse_existing()
            .expect_err("a file in place of a directory is refused");

        assert!(
            matches!(&err, CliError::ScaffoldFilesExist { files } if *files == [root.join("icons")]),
            "{err:?}"
        );
    }

    #[test]
    fn a_root_that_is_a_file_is_the_conflict() {
        let tmp = TempDir::new().expect("temp dir");
        let root = tmp.path().join("acme");
        fs::write(&root, "a file where the project goes\n").expect("write the file");

        let err = two_files(&root)
            .refuse_existing()
            .expect_err("a file in place of the root is refused");

        assert!(
            matches!(&err, CliError::ScaffoldFilesExist { files } if *files == [root.clone()]),
            "{err:?}"
        );
    }

    #[test]
    fn write_new_writes_text_and_bytes_with_their_parents() {
        let tmp = TempDir::new().expect("temp dir");

        two_files(tmp.path()).write_new().expect("written");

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
    fn write_new_never_replaces_a_file() {
        let tmp = TempDir::new().expect("temp dir");
        let existing = tmp.path().join("fun.toml");
        fs::write(&existing, "# mine\n").expect("write fun.toml");

        let err = two_files(tmp.path())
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

    /// A path no file system can hold: one name longer than any allows.
    fn too_long(root: &Path) -> PathBuf {
        root.join("x".repeat(300))
    }

    #[test]
    fn a_file_whose_existence_cannot_be_told_is_a_file_io_error() {
        let tmp = TempDir::new().expect("temp dir");
        let unreadable = too_long(tmp.path()).join("fun.toml");
        let mut files = ScaffoldFiles::under(tmp.path());
        files.text(unreadable.clone(), "[project]\n");

        let err = files
            .refuse_existing()
            .expect_err("a file that cannot be looked up is refused");

        assert!(
            matches!(&err, CliError::FileIo { path, .. } if *path == unreadable.display().to_string()),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
        assert_eq!(err.http_status_code(), 500);
    }

    #[test]
    fn a_root_whose_existence_cannot_be_told_is_a_file_io_error() {
        let tmp = TempDir::new().expect("temp dir");
        let root = too_long(tmp.path());

        let err = two_files(&root)
            .refuse_existing()
            .expect_err("a root that cannot be looked up is refused");

        assert!(
            matches!(&err, CliError::FileIo { path, .. } if *path == root.display().to_string()),
            "{err:?}"
        );
    }
}
