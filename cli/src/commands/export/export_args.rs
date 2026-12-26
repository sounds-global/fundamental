//! [`ExportArgs`]: the arguments of `fun export`.

use std::path::PathBuf;

use clap::Args;

/// Arguments for `fun export`.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// The app to export (defaults to the project's sole app)
    #[arg(value_name = "APP")]
    pub(super) app: Option<String>,

    /// The folder to write the site into (default `target/export/<app>`)
    #[arg(long, value_name = "DIR")]
    pub(super) out: Option<PathBuf>,

    /// The path the site is served under, when not the root of its host (e.g. `/docs`)
    #[arg(long, value_name = "PATH")]
    pub(super) base: Option<String>,

    /// Build with the release profile (optimized, smaller wasm bundle)
    #[arg(long)]
    pub(super) release: bool,
}
