//! [`MigrateListArgs`]: the arguments of `fun migrate list`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateListArgs {
    /// The app whose migrations should be listed.
    #[arg(long, default_value = "main")]
    pub app: String,
}
