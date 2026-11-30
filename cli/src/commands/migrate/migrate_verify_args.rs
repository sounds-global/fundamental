//! [`MigrateVerifyArgs`]: the arguments of `fun migrate verify`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateVerifyArgs {
    /// The app to verify; every app with a migration binary when omitted.
    #[arg(long)]
    pub app: Option<String>,
    /// The revision a database is upgraded from (default: `git merge-base HEAD origin/main`)
    #[arg(long)]
    pub base: Option<String>,
}
