//! [`AddArgs`]: the arguments of `fun add`, one subcommand.

use clap::Args;

use super::AddCommand;

#[derive(Debug, Args)]
pub(crate) struct AddArgs {
    #[command(subcommand)]
    pub command: AddCommand,
}
