//! [`GenerateProjectionArgs`]: the arguments of `fun generate projection`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateProjectionArgs {
    /// The projection name, a Rust identifier such as `channel_summary`; its PascalCase names the
    /// marker and the model
    pub name: String,

    /// The source models whose changes recompute the projection, each a syncable model by its
    /// path in the domain crate, e.g. `--source slices::MineRow,models::message::Message`
    #[arg(long, value_name = "MODELS", value_delimiter = ',', required = true)]
    pub source: Vec<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new projection, e.g. `--app main,web` (prompted for
    /// when omitted, among the apps that serve sync and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}
