//! The check a generator makes before it writes: its target file must not exist yet.

use std::path::Path;

use tracing::warn;

use crate::CliError;

/// Refuse when `path` already exists, so a generator never replaces a file and its edits.
///
/// A generator calls this before its first write, so a refusal leaves the project untouched.
///
/// # Errors
/// [`CliError::GeneratedFileExists`] naming `path` when it exists, and [`CliError::Io`] when
/// whether it exists cannot be told.
pub(crate) fn refuse_existing_file(path: &Path) -> Result<(), CliError> {
    let exists = path.try_exists().map_err(|e| CliError::Io {
        path: path.display().to_string(),
        reason: e.to_string(),
    })?;
    if !exists {
        return Ok(());
    }
    warn!(path = %path.display(), "the generator's target exists; refusing to overwrite it");
    Err(CliError::GeneratedFileExists {
        path: path.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn an_absent_file_is_not_refused() {
        let tmp = TempDir::new().expect("temp dir");
        assert!(refuse_existing_file(&tmp.path().join("post.rs")).is_ok());
    }

    #[test]
    fn an_existing_file_is_refused_by_name_as_a_conflict() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("post.rs");
        std::fs::write(&path, "// mine\n").expect("write the file");

        let err = refuse_existing_file(&path).expect_err("an existing file is refused");

        assert!(matches!(err, CliError::GeneratedFileExists { .. }));
        assert_eq!(err.error_code(), "CLI_085");
        assert_eq!(err.http_status_code(), 409);
        assert!(err.to_string().contains("post.rs"), "{err}");
    }
}
