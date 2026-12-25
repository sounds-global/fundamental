//! [`GenerateSliceArgs`]: the arguments of `fun generate slice`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateSliceArgs {
    /// The slice name, a Rust identifier such as `mine`; its PascalCase names the marker and model
    pub name: String,

    /// The backend the example model targets, `sql` or `cql` (default: from `fun.toml`); TypeDB
    /// stores no slice
    #[arg(long)]
    pub db: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new slice, e.g. `--app main,web` (prompted for when
    /// omitted, among the apps that serve sync and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}
