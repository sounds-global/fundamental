//! Project generation for `fun new`: a [`ProjectPlan`] written as a cargo workspace.

mod app_crate_files;
mod app_templates;
mod domain_crate_files;
mod generate_app_crate;
mod generate_domain_crate;
mod generate_native_crate;
mod islands_templates;
mod native_crate_files;
mod native_templates;
mod project_files;
mod readability;
mod scaffold_files;
mod templates;

pub(crate) use crate::commands::scaffold::ProjectPlan;
pub(crate) use app_templates::{ssr_gate, surface_items, surface_line};
pub(crate) use generate_app_crate::generate_app_crate;
pub(crate) use generate_domain_crate::generate_domain_crate;
pub(crate) use generate_native_crate::generate_native_crate;
pub(crate) use islands_templates::{islands_cargo_toml, islands_lib_rs};
pub(crate) use project_files::ProjectFiles;
pub(crate) use scaffold_files::ScaffoldFiles;
