//! [`MigrateCreateArgs`]: the arguments of `fun migrate create`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateCreateArgs {
    /// A short, descriptive name for the migration, e.g. `create_users`.
    pub name: String,
    /// The app to create the migration under.
    #[arg(long, default_value = "main")]
    pub app: String,
    /// The database engine subdirectory, e.g. `sql` or `cql`; `typeql` writes one forward-only file
    #[arg(long, default_value = "sql")]
    pub engine: String,
}
