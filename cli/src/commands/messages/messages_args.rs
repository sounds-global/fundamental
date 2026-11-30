//! [`MessagesArgs`]: the arguments of `fun messages`, one subcommand.

use clap::Args;

use super::MessagesCommand;

#[derive(Debug, Args)]
pub(crate) struct MessagesArgs {
    #[command(subcommand)]
    pub(crate) command: MessagesCommand,
}
