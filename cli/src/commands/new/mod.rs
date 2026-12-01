//! `fun new`: scaffold a new Fundamental project.

mod generate;
mod new_args;
mod run;

pub(crate) use generate::{
    CheckedScaffoldFiles, app_crate_scaffold, domain_crate_scaffold, islands_cargo_toml,
    islands_lib_rs, native_crate_scaffold, ssr_gate, surface_items, surface_line,
};
pub(crate) use new_args::NewArgs;
pub(crate) use run::run;
