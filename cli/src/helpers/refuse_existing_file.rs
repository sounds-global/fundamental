//! The check a generator makes before it asks anything: its target file must not exist yet.

use std::path::Path;

use tracing::instrument;

use crate::CliError;
use crate::helpers::ExistingFileRefusal;

/// Refuse when `path` already exists, as `refusal` says, so a command stops before it prompts or
/// writes.
///
/// This is the early check only. The write itself goes through
/// [`write_new_file`](super::write_new_file()), which refuses again in the same step as it creates
/// the file, so a command that skips this check still never replaces a file.
///
/// # Errors
/// The [refusal](ExistingFileRefusal::error) naming `path` when it exists, and [`CliError::Io`]
/// when whether it exists cannot be told.
#[instrument(skip_all, fields(path = %path.display(), ?refusal), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn refuse_existing_file(
    path: &Path,
    refusal: ExistingFileRefusal,
) -> Result<(), CliError> {
    let exists = path.try_exists().map_err(|e| CliError::Io {
        path: path.display().to_string(),
        reason: e.to_string(),
    })?;
    if exists {
        return Err(refusal.error(path));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    const GENERATED: ExistingFileRefusal = ExistingFileRefusal::Generated;

    #[test]
    fn an_absent_file_is_not_refused() {
        let tmp = TempDir::new().expect("temp dir");
        assert!(refuse_existing_file(&tmp.path().join("post.rs"), GENERATED).is_ok());
    }

    #[test]
    fn an_existing_file_is_refused_by_name_as_a_conflict() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("post.rs");
        fs::write(&path, "// mine\n").expect("write the file");

        let err = refuse_existing_file(&path, GENERATED).expect_err("an existing file is refused");

        assert!(matches!(err, CliError::GeneratedFileExists { .. }));
        assert_eq!(err.error_code(), "CLI_085");
        assert_eq!(err.http_status_code(), 409);
        assert!(err.to_string().contains("post.rs"), "{err}");
    }

    #[test]
    fn an_existing_file_is_refused_as_the_refusal_says() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("authz.rs");
        fs::write(&path, "// mine\n").expect("write the file");

        let err = refuse_existing_file(&path, ExistingFileRefusal::AuthzModule)
            .expect_err("an existing file is refused");

        assert!(matches!(err, CliError::AuthzModuleExists { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_097");
        assert_eq!(err.http_status_code(), 409);
    }

    #[test]
    fn a_path_that_cannot_be_checked_is_an_io_error() {
        let tmp = TempDir::new().expect("temp dir");
        let not_a_dir = tmp.path().join("models");
        fs::write(&not_a_dir, "a file where a directory is expected\n").expect("write the file");

        let err = refuse_existing_file(&not_a_dir.join("post.rs"), GENERATED)
            .expect_err("a path under a regular file cannot be checked");

        assert!(matches!(err, CliError::Io { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_007");
        assert_eq!(err.http_status_code(), 500);
    }
}
