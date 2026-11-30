//! [`AddCommandArgs`]: the arguments of `fun add command`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddCommandArgs {
    /// The command's address, `<namespace>:<name>`
    pub name: String,
    /// The shell command line to run, e.g. `-- cargo clippy --all-targets`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
    pub run: Vec<String>,
}
