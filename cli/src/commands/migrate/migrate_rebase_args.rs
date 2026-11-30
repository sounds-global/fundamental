//! [`MigrateRebaseArgs`]: the arguments of `fun migrate rebase`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateRebaseArgs {
    /// The branch to rebase on, such as `release/1.2` (default: the tip of `origin/main`)
    pub upstream: Option<String>,
    /// The owner crate to rebase; every owner in the workspace when omitted.
    #[arg(long, short = 'p')]
    pub package: Option<String>,
}
