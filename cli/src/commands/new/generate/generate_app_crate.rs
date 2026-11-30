//! [`generate_app_crate`]: the app crate `fun new` and `fun add app` write.

use std::path::Path;

use super::ProjectPlan;
use super::app_crate_files::app_crate_files;
use super::scaffold_files::ScaffoldFiles;
use crate::CliResult;

/// Write one app crate into `app_dir`, as `fun new` and `fun add app` both do.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) if any file cannot be written.
pub(crate) fn generate_app_crate(plan: &ProjectPlan, app_dir: &Path) -> CliResult<()> {
    let mut files = ScaffoldFiles::default();
    app_crate_files(plan, app_dir, &mut files);
    files.write()
}
