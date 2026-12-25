//! [`domain_crate_files`]: the files of the scaffolded domain crate.

use std::path::Path;

use tracing::debug;

use super::ProjectPlan;
use super::scaffold_files::ScaffoldFiles;
use super::templates::{domain_cargo_toml, domain_lib_rs};
use crate::helpers::{DomainContentHome, DomainMessages, DomainModule};
use crate::typedb::ModelRegistry;

/// Adds the files of the plan's scaffolded domain crate under the workspace `root` to `files`,
/// holding the plan's contents, as `fun new` and `fun add domain` both write them.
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
/// The models of a plan that wires TypeDB also start with their [`ModelRegistry`], declared in
/// their `mod.rs`.
fn module_files(
    plan: &ProjectPlan,
    domain: &Path,
    module: DomainModule,
    files: &mut ScaffoldFiles,
) {
    let dir = domain.join("src").join(module.name());
    let registry = module == DomainModule::Models && plan.has_typedb_registry();
    for (name, source) in plan.contents.module_files(module) {
        if registry && name == "mod.rs" {
            files.text(
                dir.join(name),
                format!("{source}{}", ModelRegistry::declaration()),
            );
        } else {
            files.text(dir.join(name), source);
        }
    }
    if registry {
        debug!("the plan wires TypeDB: the models start with their registry");
        files.text(
            dir.join(format!("{}.rs", ModelRegistry::MODULE)),
            ModelRegistry::empty().text(),
        );
    }
}
