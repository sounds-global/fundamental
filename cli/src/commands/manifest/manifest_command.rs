//! [`ManifestCommand`]: the actions of `fun manifest`.

use clap::Subcommand;

use super::show::ShowArgs;

#[derive(Debug, Subcommand)]
pub(super) enum ManifestCommand {
    /// Print a key's value and the file and line it is written at
    Show(ShowArgs),
}
