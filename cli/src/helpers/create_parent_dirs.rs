//! The [`create_parent_dirs`] step [`write_file`](fn@super::write_file) and
//! [`write_binary_file`](fn@super::write_binary_file) share: create the directories a file goes in.

use std::fs;
use std::path::Path;

use crate::CliError;

/// Create every missing directory above `path`; a path with no parent needs none.
///
/// # Errors
/// [`CliError::FileIo`] naming the parent directory when it cannot be created.
pub(super) fn create_parent_dirs(path: &Path) -> Result<(), CliError> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent).map_err(|e| CliError::file_io(parent, e)),
        None => Ok(()),
    }
}
