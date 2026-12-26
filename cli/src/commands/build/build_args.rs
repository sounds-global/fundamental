//! [`BuildArgs`]: the arguments of `fun build`.

use clap::Args;

use super::native::NativePlatform;
use super::{BuildCommand, BuildSurface};

/// Arguments for `fun build`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct BuildArgs {
    /// The app to build (defaults to the project's sole app)
    #[arg(value_name = "APP")]
    pub(super) app: Option<String>,

    /// Build with the release profile (optimized, smaller wasm bundle)
    #[arg(long)]
    pub(super) release: bool,

    /// The native platform to package for (`ios`/`android` through the Tauri CLI; default desktop)
    #[arg(long, value_enum, default_value_t = NativePlatform::Desktop)]
    pub(super) platform: NativePlatform,

    /// Package desktop installers with `cargo tauri build` instead of only compiling the host
    #[arg(long)]
    pub(super) bundle: bool,

    /// Build only one of the app's surfaces (a server image wants only `web`)
    #[arg(long, value_enum)]
    pub(super) surface: Option<BuildSurface>,

    #[command(subcommand)]
    pub(super) target: Option<BuildCommand>,
}

impl BuildArgs {
    /// `fun build <app> --release --surface web`: what a production package is built from.
    pub(crate) const fn release(app: String) -> Self {
        Self {
            app: Some(app),
            release: true,
            platform: NativePlatform::Desktop,
            bundle: false,
            surface: Some(BuildSurface::Web),
            target: None,
        }
    }

    /// `fun build <app> --surface web`, with `--release` when `release`: what a static export
    /// is written from.
    pub(crate) const fn web(app: String, release: bool) -> Self {
        Self {
            app: Some(app),
            release,
            platform: NativePlatform::Desktop,
            bundle: false,
            surface: Some(BuildSurface::Web),
            target: None,
        }
    }
}
