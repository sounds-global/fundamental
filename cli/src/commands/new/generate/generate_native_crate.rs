//! [`generate_native_crate`]: the native crate tree `fun new` and `fun add surface` write.

use std::path::Path;

use super::ProjectPlan;
use super::native_crate_files::native_crate_files;
use super::scaffold_files::ScaffoldFiles;
use crate::CliResult;

/// Write the native crate tree under `native_dir`: host crate, hooks plugin and `platforms/`.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) if any file cannot be written.
pub(crate) fn generate_native_crate(plan: &ProjectPlan, native_dir: &Path) -> CliResult<()> {
    let mut files = ScaffoldFiles::default();
    native_crate_files(plan, native_dir, &mut files);
    files.write()
}
