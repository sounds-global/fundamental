//! [`InstanceArgs`]: the arguments of a `fun local` verb that acts on this checkout's instance.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct InstanceArgs {
    /// Serve as the lane with this label (CI names its clone `ci`; a worktree is labelled from its branch)
    #[arg(long, env = "FUN_LOCAL_LABEL")]
    pub(crate) label: Option<String>,
}
