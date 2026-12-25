//! [`LocalCommand`]: the subcommands of `fun local`, one variant per verb.

use clap::Subcommand;

use super::{EnvArgs, InstanceArgs, SetupArgs};

/// The subcommands of `fun local`, one variant per verb.
#[derive(Debug, Subcommand)]
pub(crate) enum LocalCommand {
    /// Once per machine, with `sudo`: route `.test`, and nothing else, to this machine's resolver
    Setup(SetupArgs),
    /// Once per project, with `sudo`: mint the project's root if needed and trust it in every browser store
    Trust,
    /// Claim this checkout's instance: its address, its names, its certificate; run its `[local.services]`
    Up(InstanceArgs),
    /// Show this machine's projects and instances, and whether this one resolves, is trusted and runs its services
    Status(InstanceArgs),
    /// Print this checkout's instance as `NAME='value'` lines, for `eval`
    Env(EnvArgs),
    /// Give back this checkout's instance: its address, its certificate, its names; stop its services, keeping their volumes
    Forget(InstanceArgs),
}
