//! [`AddMigrationsArgs`]: the arguments of `fun add migrations`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddMigrationsArgs {
    /// The app to add the migrations directory to.
    #[arg(long, default_value = "main")]
    pub app: String,
    /// The database engine subdirectory, e.g. `sql` or `cql`; `typeql` instead wires the app to
    /// generate and apply TypeDB migrations from its models.
    #[arg(long, default_value = "sql")]
    pub engine: String,
}
