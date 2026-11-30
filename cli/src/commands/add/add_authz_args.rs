//! [`AddAuthzArgs`]: the arguments of `fun add authz`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct AddAuthzArgs {
    /// The app to add the authorization module to.
    #[arg(long, default_value = "main")]
    pub app: String,
}
