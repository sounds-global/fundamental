//! `fun build`: compile an app's build artifacts.

pub(crate) mod assets;
pub(crate) mod native;
pub(crate) mod wasm;
pub(crate) mod web;

mod build_args;
mod build_surface;
mod build_target;
mod run;

pub use build_args::BuildArgs;
pub(crate) use run::{build, run};

pub(super) use build_surface::BuildSurface;
pub(super) use build_target::BuildTarget;
