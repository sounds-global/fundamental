//! [`GenerateEventArgs`]: the arguments of `fun generate event`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateEventArgs {
    /// The event name, a Rust identifier such as `order_placed`; its PascalCase names the message
    /// type
    pub name: String,

    /// The NATS subject the message is published on, e.g. `--subject shop.orders.placed`
    /// (default: `events.<name>`)
    #[arg(long)]
    pub subject: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new event, e.g. `--app main,jobs` (prompted for when
    /// omitted, among the apps that run a worker and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}
