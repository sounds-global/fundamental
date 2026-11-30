//! [`generate_domain_crate`]: the scaffolded domain crate `fun new` and `fun add domain` write.

use std::path::Path;

use tracing::instrument;

use super::ProjectPlan;
use super::domain_crate_files::domain_crate_files;
use super::scaffold_files::ScaffoldFiles;
use crate::CliResult;

/// Write the plan's scaffolded domain crate under the workspace `root`, holding the plan's
/// contents, as `fun new` and `fun add domain` both do, so the two write the same crate for the
/// same choices. A plan with a worker also writes the sample message its handler takes into the
/// `events` module, which the plan's contents then hold. With `messages`, it writes the messages
/// directory and the `build.rs` that builds it.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) if any directory or file cannot be written.
#[instrument(
    skip_all,
    fields(
        root = %root.display(),
        domain = %plan.scaffolded_domain().dir(),
        contents = ?plan.contents.as_slice(),
        worker = plan.worker,
    )
)]
pub(crate) fn generate_domain_crate(plan: &ProjectPlan, root: &Path) -> CliResult<()> {
    let mut files = ScaffoldFiles::default();
    domain_crate_files(plan, root, &mut files);
    files.write()
}
