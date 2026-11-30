//! [`generate_domain_crate`]: the scaffolded domain crate `fun new` and `fun add domain` write.

use std::path::Path;

use tracing::{debug, instrument};

use super::ProjectPlan;
use super::scaffold_files::ScaffoldFiles;
use super::templates::{domain_cargo_toml, domain_lib_rs};
use crate::CliResult;
use crate::helpers::{DomainContentHome, DomainMessages, DomainModule};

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

/// Adds the files of the plan's scaffolded domain crate under the workspace `root` to `files`,
/// as [`generate_domain_crate`] writes them.
pub(super) fn domain_crate_files(plan: &ProjectPlan, root: &Path, files: &mut ScaffoldFiles) {
    let domain = root.join(plan.scaffolded_domain().dir());
    files.text(domain.join("Cargo.toml"), domain_cargo_toml(plan));
    files.text(domain.join("src").join("lib.rs"), domain_lib_rs(plan));
    for content in plan.contents.as_slice() {
        match content.home() {
            DomainContentHome::Module(module) => module_files(plan, &domain, module, files),
            DomainContentHome::Messages => {
                debug!(
                    content = content.name(),
                    "the choice brings no module under src/; writing its messages parts"
                );
                for (path, contents) in DomainMessages::new_files(&domain) {
                    files.text(path, contents);
                }
            }
        }
    }
}

/// Adds the files `module` starts with in the domain crate at `domain` to `files`, as the plan's
/// [`ScaffoldedContents::module_files`](crate::helpers::ScaffoldedContents::module_files) gives
/// them: the worker's sample for the events of a plan with a worker, the module's stub otherwise.
fn module_files(
    plan: &ProjectPlan,
    domain: &Path,
    module: DomainModule,
    files: &mut ScaffoldFiles,
) {
    let dir = domain.join("src").join(module.name());
    for (name, source) in plan.contents.module_files(module) {
        files.text(dir.join(name), source);
    }
}
