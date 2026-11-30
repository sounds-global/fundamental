//! [`MigrateRegenerateArgs`]: the arguments of `fun migrate regenerate`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateRegenerateArgs {
    /// The owner crate whose files to rewrite; every owner in the workspace when omitted.
    #[arg(long, short = 'p')]
    pub package: Option<String>,
}
