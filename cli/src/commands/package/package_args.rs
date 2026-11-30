//! [`PackageArgs`]: the arguments of `fun package`.

use std::path::PathBuf;

use clap::Args;

/// Arguments for `fun package`.
#[derive(Debug, Args)]
pub struct PackageArgs {
    /// The app to package (defaults to the project's sole app)
    #[arg(value_name = "APP")]
    pub(super) app: Option<String>,

    /// Where to write it (default `target/package/<app>-production-<commit>.tar.zst`)
    #[arg(long, value_name = "PATH")]
    pub(super) out: Option<PathBuf>,
}
