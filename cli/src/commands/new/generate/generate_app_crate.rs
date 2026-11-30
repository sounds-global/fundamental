//! [`generate_app_crate`]: the files of the app crate `fun new` and `fun add app` write.

use std::path::Path;

use super::ProjectPlan;
use super::app_crate_files::app_crate_files;
use super::scaffold_files::ScaffoldFiles;

/// The files of one app crate under `app_dir`, as `fun new` and `fun add app` both write them;
/// none is written yet, so the caller can refuse any already in the way before it changes
/// anything.
#[must_use]
pub(crate) fn generate_app_crate(plan: &ProjectPlan, app_dir: &Path) -> ScaffoldFiles {
    let mut files = ScaffoldFiles::default();
    app_crate_files(plan, app_dir, &mut files);
    files
}
