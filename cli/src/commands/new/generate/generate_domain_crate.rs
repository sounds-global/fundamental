//! [`generate_domain_crate`]: the scaffolded domain crate `fun new` and `fun add domain` write.

use std::path::Path;

use tracing::debug;

use super::ProjectPlan;
use super::templates::{domain_cargo_toml, domain_lib_rs};
use crate::CliResult;
use crate::helpers::{DomainContent, WorkerSample, write_file};

/// Write the plan's scaffolded domain crate under the workspace `root`, holding the plan's
/// contents, as `fun new` and `fun add domain` both do, so the two write the same crate for the
/// same choices. A plan with a worker also writes the sample message its handler takes into the
/// `events` module, which the plan's contents then hold.
///
/// # Errors
/// [`CliError::Io`](crate::CliError::Io) if any directory or file cannot be written.
pub(crate) fn generate_domain_crate(plan: &ProjectPlan, root: &Path) -> CliResult<()> {
    let domain = root.join(plan.scaffolded_domain().dir());
    write_file(&domain.join("Cargo.toml"), &domain_cargo_toml(plan))?;
    write_file(&domain.join("src").join("lib.rs"), &domain_lib_rs(plan))?;
    for content in &plan.contents {
        let module = content.module();
        let dir = domain.join("src").join(module.name());
        let sampled = plan.worker && *content == DomainContent::Events;
        debug!(
            module = module.name(),
            worker = plan.worker,
            sampled,
            "chose what the domain module starts with: the worker's sample or the stub"
        );
        if sampled {
            write_file(&dir.join("mod.rs"), &WorkerSample::module_source())?;
            write_file(&dir.join(WorkerSample::FILE_NAME), WorkerSample::SOURCE)?;
        } else {
            write_file(&dir.join("mod.rs"), module.stub())?;
        }
    }
    Ok(())
}
