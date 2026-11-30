//! [`MigrateRunArgs`]: the arguments of `fun migrate check`, `apply` and `status`, which run an app's `migrate` binary.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateRunArgs {
    /// The app whose `migrate` binary to run.
    #[arg(long)]
    pub app: Option<String>,
    /// The migration binary (a `[[bin]]` using `migrate_main!`; default `<app>-migrate`, then `migrate`)
    #[arg(long)]
    pub bin: Option<String>,
}
