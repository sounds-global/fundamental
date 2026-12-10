//! `fun dev`: run one app or a set from one cargo invocation, rebuilding and restarting on change.

mod dev_args;
mod dev_instance;
mod dev_run;
mod run;
mod server_run;
mod surface_names;
#[cfg(test)]
mod targets;

pub use dev_args::DevArgs;
pub(crate) use run::run;
