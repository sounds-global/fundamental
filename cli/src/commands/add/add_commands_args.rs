//! [`AddCommandsArgs`]: the arguments of `fun add commands`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddCommandsArgs {
    /// The app to add the `commands` binary to.
    #[arg(long, default_value = "main")]
    pub app: String,
}
