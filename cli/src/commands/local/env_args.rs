//! [`EnvArgs`]: the arguments of `fun local env`.

use clap::Args;

use super::InstanceArgs;

#[derive(Debug, Args)]
pub(crate) struct EnvArgs {
    #[command(flatten)]
    pub(crate) instance: InstanceArgs,
    /// Print only the project, role, label and suffixes, known before anything is claimed
    #[arg(long)]
    pub(crate) names: bool,
}
