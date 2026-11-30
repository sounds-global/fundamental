//! [`AddCommandArgs`]: the arguments of `fun add command`.
//!
//! It holds the arguments of the one `fun add command` verb; the enum of every `fun add` verb is
//! [`AddCommand`](super::AddCommand), and `fun add commands` takes
//! [`AddCommandsArgs`](super::AddCommandsArgs).

use clap::Args;

/// The arguments of the one `fun add command` verb.
///
/// The enum of every `fun add` verb is [`AddCommand`](super::AddCommand), and `fun add commands`
/// takes [`AddCommandsArgs`](super::AddCommandsArgs).
#[derive(Debug, Args)]
pub(crate) struct AddCommandArgs {
    /// The command's address, `<namespace>:<name>`
    pub name: String,
    /// The shell command line to run, e.g. `-- cargo clippy --all-targets`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
    pub run: Vec<String>,
}
