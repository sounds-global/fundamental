//! [`GenerateNamespaceArgs`]: the arguments of `fun generate namespace`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateNamespaceArgs {
    /// The namespace name, a Rust identifier such as `document`; its PascalCase names the type
    pub name: String,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose assembled schema gains the new namespace, e.g. `--app main,web` (prompted
    /// for when omitted, among the apps that depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}
