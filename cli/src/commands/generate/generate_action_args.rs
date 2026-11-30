//! [`GenerateActionArgs`]: the arguments of `fun generate action`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateActionArgs {
    /// The action name, a Rust identifier such as `greet`; its PascalCase prefixes the types
    pub name: String,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new action, e.g. `--app main,web` (prompted for when
    /// omitted, among the apps that serve actions and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}
