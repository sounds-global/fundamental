//! [`BuildSurface`]: the one surface `fun build --surface` builds.

use clap::ValueEnum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(super) enum BuildSurface {
    /// The browser bundle only: the wasm hydrate build, its stylesheet and assets
    Web,
    /// The native webview bundle and host only
    Native,
}
