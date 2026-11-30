//! The [`read_if_present`] helper: read a file a command may find missing.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use tracing::{debug, instrument};

use crate::CliError;

/// The text of the file at `path`, or `None` when there is no such file, which is logged; the
/// caller decides, and logs, what a missing file stands for.
///
/// # Errors
/// [`CliError::FileIo`] with the I/O error as its cause when the file exists but cannot be read;
/// the command's span logs it.
#[instrument(level = "debug", skip_all, fields(path = %path.display()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
pub(crate) fn read_if_present(path: &Path) -> Result<Option<String>, CliError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!(path = %path.display(), "no such file; read as absent");
            Ok(None)
        }
        Err(e) => Err(CliError::file_io(path, e)),
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    #[test]
    fn a_file_is_read_whole() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "pub mod models;\n").unwrap();
        assert_eq!(
            read_if_present(&path).unwrap().as_deref(),
            Some("pub mod models;\n")
        );
    }

    #[test]
    fn an_empty_file_is_present_and_empty() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "").unwrap();
        assert_eq!(read_if_present(&path).unwrap().as_deref(), Some(""));
    }

    #[test]
    fn a_missing_file_is_absent_and_logged() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let (read, logs) = logged(|| read_if_present(&path));
        assert_eq!(read.unwrap(), None);
        assert!(logs.contains("no such file; read as absent"), "{logs}");
    }

    #[test]
    fn a_file_that_cannot_be_read_keeps_the_io_error_as_its_cause() {
        let tmp = TempDir::new().unwrap();
        let err = read_if_present(tmp.path()).expect_err("a directory is not a file");
        assert!(
            matches!(&err, CliError::FileIo { path, .. } if *path == tmp.path().display().to_string()),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
        assert!(err.source().is_some(), "{err:?}");
    }
}
