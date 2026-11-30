//! [`AddCommandsArgs`]: the arguments of `fun add commands`.
//!
//! It holds the arguments of the one `fun add commands` verb; the enum of every `fun add` verb is
//! [`AddCommand`](super::AddCommand), and `fun add command` takes
//! [`AddCommandArgs`](super::AddCommandArgs).

use clap::Args;

/// The arguments of the one `fun add commands` verb.
///
/// The enum of every `fun add` verb is [`AddCommand`](super::AddCommand), and `fun add command`
/// takes [`AddCommandArgs`](super::AddCommandArgs).
#[derive(Debug, Args)]
pub(crate) struct AddCommandsArgs {
    /// The app to add the `commands` binary to.
    #[arg(long, default_value = "main")]
    pub app: String,
}
