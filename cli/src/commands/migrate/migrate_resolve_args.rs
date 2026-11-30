//! [`MigrateResolveArgs`]: the arguments of `fun migrate resolve`.

use clap::{ArgGroup, Args};

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("act").required(true).args(["retry", "applied"])))]
pub(crate) struct MigrateResolveArgs {
    /// The failed migration, as `fun migrate status` names it.
    pub name: String,
    /// Run the failed step and every step after it again.
    #[arg(long)]
    pub retry: bool,
    /// Record it applied: refused unless the live catalog shows everything it makes.
    #[arg(long)]
    pub applied: bool,
    /// Why, as the resolution record keeps it.
    #[arg(long)]
    pub reason: String,
    /// The app whose `migrate` binary to run.
    #[arg(long)]
    pub app: Option<String>,
    /// The migration binary name; defaults to `<app>-migrate`, falling back to `migrate`.
    #[arg(long)]
    pub bin: Option<String>,
}
