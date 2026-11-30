//! `fun local`: every project develops at its real names, on `.test`, over HTTPS.

mod env_args;
mod instance_args;
mod local_args;
mod local_command;
mod run;
mod setup_args;

pub(crate) use local_args::LocalArgs;
pub(crate) use run::run;

pub(super) use env_args::EnvArgs;
pub(super) use instance_args::InstanceArgs;
pub(super) use local_command::LocalCommand;
pub(super) use setup_args::SetupArgs;
