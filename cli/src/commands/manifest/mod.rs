//! The `fun manifest` subcommand: read the project's settings key by key.

mod manifest_args;
mod manifest_command;
mod run;
mod show;

pub(crate) use manifest_args::ManifestArgs;
pub(crate) use run::run;

pub(super) use manifest_command::ManifestCommand;
