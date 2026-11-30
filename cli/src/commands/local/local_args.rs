//! [`LocalArgs`]: the arguments of `fun local`, one verb.

use clap::Args;

use super::LocalVerb;

#[derive(Debug, Args)]
pub(crate) struct LocalArgs {
    #[command(subcommand)]
    pub(crate) verb: LocalVerb,
}
