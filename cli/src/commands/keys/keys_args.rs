//! [`KeysArgs`]: the arguments of `fun keys`, one subcommand.

use clap::Args;

use super::KeysCommand;

#[derive(Debug, Args)]
pub(crate) struct KeysArgs {
    #[command(subcommand)]
    pub(crate) command: KeysCommand,
}
