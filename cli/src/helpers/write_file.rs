//! The [`write_file`] helper: write a file, creating parent directories.

use std::fs;
use std::path::Path;

use tracing::instrument;

use crate::CliError;

/// Write `contents` to `path`, creating any missing parent directories.
///
/// # Errors
/// [`CliError::FileIo`] if a parent directory or the file cannot be written; the caller's span logs
/// it where it is handled.
#[instrument(level = "debug", skip_all, fields(path = %path.display()))]
pub(crate) fn write_file(path: &Path, contents: &str) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::file_io(parent, e))?;
    }
    fs::write(path, contents).map_err(|e| CliError::file_io(path, e))
}
