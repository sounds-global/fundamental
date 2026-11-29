//! [`generate_domain_crate`]: the scaffolded domain crate `fun new` and `fun add domain` write.

use std::path::Path;

use tracing::{debug, instrument};

use super::ProjectPlan;
use super::templates::{domain_cargo_toml, domain_lib_rs};
use crate::CliResult;
use crate::helpers::{
    DomainContent, DomainContentHome, DomainMessages, DomainModule, WorkerSample, write_file,
};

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
        contents = ?plan.contents,
        worker = plan.worker,
    ),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn generate_domain_crate(plan: &ProjectPlan, root: &Path) -> CliResult<()> {
    let domain = root.join(plan.scaffolded_domain().dir());
    write_file(&domain.join("Cargo.toml"), &domain_cargo_toml(plan))?;
    write_file(&domain.join("src").join("lib.rs"), &domain_lib_rs(plan))?;
    for content in &plan.contents {
        match content.home() {
            DomainContentHome::Module(module) => write_module(plan, &domain, *content, module)?,
            DomainContentHome::Messages => {
                debug!(
                    content = content.name(),
                    "the choice brings no module under src/; writing its messages parts"
                );
                DomainMessages::write_new(&domain)?;
            }
        }
    }
    Ok(())
}

/// Writes the `mod.rs` of `module`, which `content` brings, into the domain crate at `domain`:
/// the worker's sample for the events of a plan with a worker, the module's stub otherwise.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) if a directory or file cannot be written.
#[instrument(
    skip_all,
    fields(domain = %domain.display(), module = module.name()),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn write_module(
    plan: &ProjectPlan,
    domain: &Path,
    content: DomainContent,
    module: DomainModule,
) -> CliResult<()> {
    let dir = domain.join("src").join(module.name());
    let sampled = plan.worker && content == DomainContent::Events;
    debug!(
        module = module.name(),
        worker = plan.worker,
        sampled,
        "chose what the domain module starts with: the worker's sample or the stub"
    );
    if sampled {
        write_file(&dir.join("mod.rs"), &WorkerSample::module_source())?;
        write_file(&dir.join(WorkerSample::FILE_NAME), WorkerSample::SOURCE)
    } else {
        write_file(&dir.join("mod.rs"), module.stub())
    }
}
