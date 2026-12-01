//! [`native_crate_scaffold`]: the files of the native crate tree `fun new` and `fun add surface`
//! write.

use std::path::Path;

use super::ProjectPlan;
use super::native_crate_files::native_crate_files;
use super::scaffold_files::ScaffoldFiles;

/// The files of the native crate tree under `native_dir`: host crate, hooks plugin and
/// `platforms/`, held with `native_dir` as their root. None is written yet, so the caller can refuse any already in the way before it
/// changes anything.
#[must_use]
pub(crate) fn native_crate_scaffold(plan: &ProjectPlan, native_dir: &Path) -> ScaffoldFiles {
    let mut files = ScaffoldFiles::under(native_dir);
    native_crate_files(plan, native_dir, &mut files);
    files
}
