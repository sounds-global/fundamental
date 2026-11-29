//! The [`write_new_file`] helper: create a file that must not exist yet, and never replace one.

use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Write as _};
use std::path::Path;

use tracing::instrument;

use crate::CliError;
use crate::helpers::ExistingFileRefusal;

/// Create `path` with `contents`, creating any missing parent directories, and refuse when the
/// file already exists, as `refusal` says.
///
/// The refusal and the creation are one step (`create_new`), so a file that appears at any moment
/// before the write is kept, with its edits. A refusal writes nothing: the parent of a file that
/// exists already exists too.
///
/// # Errors
/// The [refusal](ExistingFileRefusal::error) naming `path` when it exists, and [`CliError::Io`]
/// if a parent directory or the file cannot be written.
#[instrument(skip_all, fields(path = %path.display(), ?refusal), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn write_new_file(
    path: &Path,
    contents: &str,
    refusal: ExistingFileRefusal,
) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, &e))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| open_error(path, &e, refusal))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| io_error(path, &e))
}

/// The error for a failed `create_new` open: `refusal` when the file exists, else an I/O error.
fn open_error(path: &Path, error: &Error, refusal: ExistingFileRefusal) -> CliError {
    if error.kind() == ErrorKind::AlreadyExists {
        return refusal.error(path);
    }
    io_error(path, error)
}

fn io_error(path: &Path, error: &Error) -> CliError {
    CliError::Io {
        path: path.display().to_string(),
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    const GENERATED: ExistingFileRefusal = ExistingFileRefusal::Generated;

    #[test]
    fn a_new_file_is_written_with_its_missing_parents() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("models").join("post.rs");

        write_new_file(&path, "pub struct Post;\n", GENERATED).expect("a new file is written");

        assert_eq!(
            fs::read_to_string(&path).expect("read the file"),
            "pub struct Post;\n"
        );
    }

    #[test]
    fn an_existing_file_is_refused_by_name_as_a_conflict() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("post.rs");
        fs::write(&path, "// mine\n").expect("write the file");

        let err = write_new_file(&path, "// generated\n", GENERATED)
            .expect_err("an existing file is refused");

        assert!(matches!(err, CliError::GeneratedFileExists { .. }));
        assert_eq!(err.error_code(), "CLI_085");
        assert_eq!(err.http_status_code(), 409);
        assert!(err.to_string().contains("post.rs"), "{err}");
    }

    #[test]
    fn a_refused_file_keeps_its_contents() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("post.rs");
        fs::write(&path, "// mine\n").expect("write the file");

        write_new_file(&path, "// generated\n", GENERATED)
            .expect_err("an existing file is refused");

        assert_eq!(
            fs::read_to_string(&path).expect("read the file"),
            "// mine\n"
        );
    }

    #[test]
    fn an_existing_file_is_refused_as_the_refusal_says() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().join("authz.rs");
        fs::write(&path, "// mine\n").expect("write the file");

        let err = write_new_file(&path, "// generated\n", ExistingFileRefusal::AuthzModule)
            .expect_err("an existing file is refused");

        assert!(matches!(err, CliError::AuthzModuleExists { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_097");
        assert_eq!(err.http_status_code(), 409);
    }

    #[test]
    fn an_unwritable_parent_is_an_io_error() {
        let tmp = TempDir::new().expect("temp dir");
        let not_a_dir = tmp.path().join("models");
        fs::write(&not_a_dir, "a file where a directory is expected\n").expect("write the file");

        let err = write_new_file(&not_a_dir.join("post.rs"), "pub struct Post;\n", GENERATED)
            .expect_err("a file cannot be created under a regular file");

        assert!(matches!(err, CliError::Io { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_007");
        assert_eq!(err.http_status_code(), 500);
    }
}
