//! [`SetupArgs`]: the arguments of `fun local setup`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct SetupArgs {
    /// Print every file `setup` would write as root, and write nothing.
    #[arg(long)]
    pub(crate) print: bool,
}
