//! The [`write_binary_file`] helper: write raw bytes, creating parent directories.

use std::fs;
use std::path::Path;

use tracing::instrument;

use super::create_parent_dirs::create_parent_dirs;
use crate::CliError;

/// Write `bytes` to `path`, creating any missing parent directories.
///
/// # Errors
/// [`CliError::FileIo`] if a parent directory or the file cannot be written; the caller's span logs
/// it where it is handled.
#[instrument(level = "debug", skip_all, fields(path = %path.display(), len = bytes.len()))]
pub(crate) fn write_binary_file(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    create_parent_dirs(path)?;
    fs::write(path, bytes).map_err(|e| CliError::file_io(path, e))
}

#[cfg(test)]
mod tests {
    use fundamental::Error as _;

    use super::write_binary_file;
    use crate::CliError;

    #[test]
    fn writes_bytes_creating_parents() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let path = tmp.path().join("a").join("b.bin");
        write_binary_file(&path, &[1, 2, 3]).expect("writes");
        assert_eq!(std::fs::read(&path).expect("reads"), vec![1, 2, 3]);
    }

    #[test]
    fn an_unwritable_path_is_a_file_io_error_naming_the_parent() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"a file, not a directory").expect("writes the blocker");
        let err = write_binary_file(&blocker.join("b.bin"), &[1]).expect_err("parent is a file");
        assert_eq!(err.error_code(), "CLI_102");
        assert!(
            matches!(&err, CliError::FileIo { path, .. } if *path == blocker.display().to_string()),
            "{err:?}"
        );
    }
}
