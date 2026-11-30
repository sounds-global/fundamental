//! [`ManifestArgs`]: the arguments of `fun manifest`, and the dispatch to each action.

use clap::Args;

use super::ManifestCommand;
use super::show;
use crate::{CliResult, CommandContext};

#[derive(Debug, Args)]
pub(crate) struct ManifestArgs {
    #[command(subcommand)]
    command: ManifestCommand,
}

/// Dispatch `fun manifest` to its action.
///
/// # Errors
/// Whatever the action returns.
pub(crate) fn run(args: ManifestArgs, ctx: CommandContext) -> CliResult<()> {
    match args.command {
        ManifestCommand::Show(args) => show::run(&args, &ctx),
    }
}
