//! `fun manifest`: dispatch to the action named on the command line.

use super::{ManifestArgs, ManifestCommand, show};
use crate::{CliResult, CommandContext};

/// Dispatch `fun manifest` to its action.
///
/// # Errors
/// Whatever the action returns.
pub(crate) fn run(args: ManifestArgs, ctx: CommandContext) -> CliResult<()> {
    match args.command {
        ManifestCommand::Show(args) => show::run(&args, &ctx),
    }
}
