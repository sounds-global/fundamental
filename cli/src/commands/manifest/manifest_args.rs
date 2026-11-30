//! [`ManifestArgs`]: the arguments of `fun manifest`, one action.

use clap::Args;

use super::ManifestCommand;

#[derive(Debug, Args)]
pub(crate) struct ManifestArgs {
    #[command(subcommand)]
    pub(super) command: ManifestCommand,
}
