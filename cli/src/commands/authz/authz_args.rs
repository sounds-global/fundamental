//! [`AuthzArgs`]: the arguments of `fun authz`, one subcommand.

use clap::Args;

use super::AuthzCommand;

#[derive(Debug, Args)]
pub(crate) struct AuthzArgs {
    #[command(subcommand)]
    pub(super) command: AuthzCommand,
}
