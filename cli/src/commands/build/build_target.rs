//! [`BuildTarget`]: the subcommands of `fun build`.

use clap::Subcommand;

use super::wasm::WasmArgs;

#[derive(Debug, Subcommand)]
pub(super) enum BuildTarget {
    /// Build a `#[wasm_bindgen]` crate into a scoped npm package with `wasm-pack`
    Wasm(WasmArgs),
}
