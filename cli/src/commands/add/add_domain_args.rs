//! [`AddDomainArgs`]: the arguments of `fun add domain`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddDomainArgs {
    /// Name of the domain to create, at `domain/<name>/` as the package `domain_<name>`
    pub name: String,
    /// What the domain is set up for, as on `fun new`, e.g. `--with models,actions`; `none` for a
    /// bare crate (prompted for when omitted; unattended, none)
    #[arg(long, value_name = "CONTENTS", value_delimiter = ',')]
    pub with: Option<Vec<String>>,
    /// The apps that use the domain, e.g. `--app main,web` (prompted for when omitted, none
    /// ticked; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
    /// The existing domains the new one depends on, e.g. `--on shared` (never prompted for)
    #[arg(long, value_name = "DOMAINS", value_delimiter = ',')]
    pub on: Option<Vec<String>>,
    /// Skip all interactive prompts, taking defaults
    #[arg(long)]
    pub yes: bool,
}
