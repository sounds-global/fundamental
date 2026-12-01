//! `fun build`: compile an app's build artifacts.

pub(crate) mod assets;
pub(crate) mod native;
pub(crate) mod wasm;
pub(crate) mod web;

mod build_step;

mod build_args;
mod build_command;
mod build_surface;
mod run;

pub use build_args::BuildArgs;
pub(crate) use run::run;

pub(super) use build_step::build_step;

pub(super) use build_command::BuildCommand;
pub(super) use build_surface::BuildSurface;
