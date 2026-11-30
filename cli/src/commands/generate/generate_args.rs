//! [`GenerateArgs`]: the arguments of `fun generate`, one subcommand.

use clap::Args;

use super::GenerateCommand;

#[derive(Debug, Args)]
pub(crate) struct GenerateArgs {
    #[command(subcommand)]
    pub command: GenerateCommand,
}
