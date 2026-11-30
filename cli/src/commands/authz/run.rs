//! `fun authz`: dispatch to the verb named on the command line.

use super::{AuthzArgs, AuthzCommand, check, delete, expand, list_objects, schema_validate, write};
use crate::{CliResult, CommandContext};

pub(crate) fn run(args: AuthzArgs, ctx: CommandContext) -> CliResult<()> {
    match args.command {
        AuthzCommand::SchemaValidate(args) => schema_validate::run(args, ctx),
        AuthzCommand::Check(args) => check::run(args, ctx),
        AuthzCommand::Write(args) => write::run(args, ctx),
        AuthzCommand::Delete(args) => delete::run(args, ctx),
        AuthzCommand::Expand(args) => expand::run(args, ctx),
        AuthzCommand::ListObjects(args) => list_objects::run(args, ctx),
    }
}
