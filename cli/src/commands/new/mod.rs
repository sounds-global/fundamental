//! `fun new`: scaffold a new Fundamental project.

mod generate;
mod new_args;
mod run;

pub(crate) use generate::{
    ScaffoldFiles, generate_app_crate, generate_domain_crate, generate_native_crate,
    islands_cargo_toml, islands_lib_rs, ssr_gate, surface_items, surface_line,
};
pub(crate) use new_args::NewArgs;
pub(crate) use run::run;
