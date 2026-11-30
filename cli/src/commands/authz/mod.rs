//! `fun authz`: work with the native authorization engine.

mod authz_args;
mod authz_command;
mod check;
mod client;
mod delete;
mod expand;
mod list_objects;
mod refs;
mod schema_validate;
mod write;

use fundamental::authz::service::RpcError;

use crate::{CliError, CliResult, CommandContext};

pub(crate) use authz_args::AuthzArgs;
pub(crate) use schema_validate::SchemaValidateArgs;

use authz_command::AuthzCommand;

const DEFAULT_NATS_URL: &str = "nats://127.0.0.1:4222";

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

/// Keeps the service's own stable code: a backend failure is surfaced, never a silent deny.
fn service_error(error: RpcError) -> CliError {
    CliError::AuthzServiceError {
        code: error.code,
        message: error.message,
    }
}
