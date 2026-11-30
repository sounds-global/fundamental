//! [`GenerateMessageArgs`]: the arguments of `fun generate message`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateMessageArgs {
    /// The message id, dotted parts of lowercase snake case such as `panel.save_for_owner`; it
    /// is called as `m::panel::save_for_owner` after the next build
    pub name: String,

    /// The message in the source language, one line of MessageFormat 2 such as
    /// `--text 'Hello {$name}'` (default: the id's last part as words, `Save for owner`)
    #[arg(long)]
    pub text: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,
}
