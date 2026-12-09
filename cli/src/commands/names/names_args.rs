//! [`NamesArgs`]: the arguments of `fun names`, one subcommand.

use clap::Args;

use super::NamesCommand;

#[derive(Debug, Args)]
pub(crate) struct NamesArgs {
    #[command(subcommand)]
    pub(crate) command: NamesCommand,
}
