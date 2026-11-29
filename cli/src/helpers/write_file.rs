//! The [`write_file`] helper: write a file, creating parent directories.

use std::fs;
use std::path::Path;

use tracing::instrument;

use super::create_parent_dirs::create_parent_dirs;
use crate::CliError;

/// Write `contents` to `path`, creating any missing parent directories.
///
/// # Errors
/// [`CliError::FileIo`] if a parent directory or the file cannot be written; the caller's span logs
/// it where it is handled.
#[instrument(level = "debug", skip_all, fields(path = %path.display()))]
pub(crate) fn write_file(path: &Path, contents: &str) -> Result<(), CliError> {
    create_parent_dirs(path)?;
    fs::write(path, contents).map_err(|e| CliError::file_io(path, e))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::write_file;
    use crate::helpers::assert_file_io;

    #[test]
    fn writes_text_creating_parents() {
        let tmp = TempDir::new().expect("tempdir");
        let path = tmp.path().join("a").join("b.rs");
        write_file(&path, "pub struct Post;\n").expect("writes");
        assert_eq!(
            fs::read_to_string(&path).expect("reads"),
            "pub struct Post;\n"
        );
    }

    #[test]
    fn an_unwritable_path_is_a_file_io_error_naming_the_parent() {
        let tmp = TempDir::new().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        fs::write(&blocker, b"a file, not a directory").expect("writes the blocker");

        let err = write_file(&blocker.join("b.rs"), "x").expect_err("parent is a file");

        assert_file_io(&err, &blocker);
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_a_file_io_error_naming_it() {
        let tmp = TempDir::new().expect("tempdir");
        let path = tmp.path().join("b.rs");
        fs::create_dir(&path).expect("a directory where the file goes");

        let err = write_file(&path, "x").expect_err("a directory cannot be written");

        assert_file_io(&err, &path);
    }
}
