//! [`MigrateGenerateArgs`]: the arguments of `fun migrate generate`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateGenerateArgs {
    /// The new file's name after its number, such as `article_standfirst`; `baseline` for the first snapshot
    pub name: String,
    /// The owner crate to generate for; every owner in the workspace when omitted.
    #[arg(long, short = 'p')]
    pub package: Option<String>,
}
