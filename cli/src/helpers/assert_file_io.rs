//! [`assert_file_io`]: the check a unit test makes that an error is a [`CliError::FileIo`] naming a
//! path.

use std::path::Path;

use fundamental::Error as _;

use crate::CliError;

/// Assert that `err` is [`CliError::FileIo`] (`CLI_102`) naming `path`.
///
/// # Panics
/// When `err` is another variant, has another code or names another path.
#[track_caller]
pub(crate) fn assert_file_io(err: &CliError, path: &Path) {
    assert_eq!(err.error_code(), "CLI_102", "{err:?}");
    let expected = path.display().to_string();
    assert!(
        matches!(err, CliError::FileIo { path: named, .. } if *named == expected),
        "expected a FileIo naming {expected}, got {err:?}"
    );
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn a_file_io_error_naming_the_path_passes() {
        let path = Path::new("apps/web/Cargo.toml");
        let err = CliError::file_io(path, io::Error::from(io::ErrorKind::NotFound));
        assert_file_io(&err, path);
    }

    #[test]
    #[should_panic(expected = "expected a FileIo naming apps/web/Cargo.toml")]
    fn a_file_io_error_naming_another_path_fails() {
        let err = CliError::file_io(
            Path::new("apps/api/Cargo.toml"),
            io::Error::from(io::ErrorKind::NotFound),
        );
        assert_file_io(&err, Path::new("apps/web/Cargo.toml"));
    }
}
