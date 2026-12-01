//! Project generation for `fun new`: a [`ProjectPlan`] written as a cargo workspace.

mod app_crate_files;
mod app_crate_scaffold;
mod app_templates;
mod domain_crate_files;
mod domain_crate_scaffold;
mod islands_templates;
mod native_crate_files;
mod native_crate_scaffold;
mod native_templates;
mod project_files;
mod readability;
mod scaffold_files;
mod templates;

pub(crate) use crate::commands::scaffold::ProjectPlan;
pub(crate) use app_crate_scaffold::app_crate_scaffold;
pub(crate) use app_templates::{ssr_gate, surface_items, surface_line};
pub(crate) use domain_crate_scaffold::domain_crate_scaffold;
pub(crate) use islands_templates::{islands_cargo_toml, islands_lib_rs};
pub(crate) use native_crate_scaffold::native_crate_scaffold;
pub(crate) use project_files::ProjectFiles;
pub(crate) use scaffold_files::CheckedScaffoldFiles;
