//! The [`create_parent_dirs`] step [`write_file`](fn@super::write_file) and
//! [`write_binary_file`](fn@super::write_binary_file) share: create the directories a file goes in.

use std::fs;
use std::path::Path;

use tracing::instrument;

use crate::CliError;

/// Create every missing directory above `path`; a path with no parent needs none.
///
/// # Errors
/// [`CliError::FileIo`] naming the parent directory when it cannot be created.
#[instrument(level = "debug", skip_all, fields(path = %path.display()))]
pub(super) fn create_parent_dirs(path: &Path) -> Result<(), CliError> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent).map_err(|e| CliError::file_io(parent, e)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use tempfile::TempDir;

    use super::create_parent_dirs;
    use crate::helpers::assert_file_io;

    #[test]
    fn every_missing_parent_is_created() {
        let tmp = TempDir::new().expect("tempdir");
        let path = tmp.path().join("a").join("b").join("c.rs");
        create_parent_dirs(&path).expect("created");
        assert!(tmp.path().join("a").join("b").is_dir());
    }

    #[test]
    fn a_path_with_no_parent_needs_none() {
        create_parent_dirs(Path::new("/")).expect("nothing to create");
    }

    #[test]
    fn a_parent_that_is_a_file_is_a_file_io_error_naming_it() {
        let tmp = TempDir::new().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        fs::write(&blocker, b"a file, not a directory").expect("writes the blocker");

        let err = create_parent_dirs(&blocker.join("c.rs")).expect_err("parent is a file");

        assert_file_io(&err, &blocker);
    }
}
