//! [`AddSeedsArgs`]: the arguments of `fun add seeds`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddSeedsArgs {
    /// The app to add the seeds directory to.
    #[arg(long, default_value = "main")]
    pub app: String,
}
