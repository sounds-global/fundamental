//! [`NamesCommand`]: the subcommands of `fun names`.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub(crate) enum NamesCommand {
    /// Fail when an app mounts a job, slice or projection name its `names.lock` does not hold
    Check {
        /// Only this app
        #[arg(short, long)]
        app: Option<String>,
    },
}
