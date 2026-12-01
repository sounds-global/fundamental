//! [`domain_crate_scaffold`]: the files of the scaffolded domain crate `fun new` and
//! `fun add domain` write.

use std::path::Path;

use tracing::instrument;

use super::ProjectPlan;
use super::domain_crate_files::domain_crate_files;
use super::scaffold_files::ScaffoldFiles;

/// The files of the plan's scaffolded domain crate under the workspace `root`, holding the plan's
/// contents, as `fun new` and `fun add domain` both write them, so the two write the same crate
/// for the same choices. A plan with a worker also has the sample message its handler takes in
/// the `events` module, which the plan's contents then hold. With `messages`, it has the messages
/// directory and the `build.rs` that builds it. The files are held with `root` as their root.
/// None is written yet.
#[instrument(
    skip_all,
    fields(
        root = %root.display(),
        domain = %plan.scaffolded_domain().dir(),
        contents = ?plan.contents.as_slice(),
        worker = plan.worker,
    )
)]
#[must_use]
pub(crate) fn domain_crate_scaffold(plan: &ProjectPlan, root: &Path) -> ScaffoldFiles {
    let mut files = ScaffoldFiles::under(root);
    domain_crate_files(plan, root, &mut files);
    files
}
