//! [`BuildCommand`]: the subcommands of `fun build`.

use clap::Subcommand;

use super::wasm::WasmArgs;

/// The subcommands of `fun build`, one variant per verb.
#[derive(Debug, Subcommand)]
pub(crate) enum BuildCommand {
    /// Build a `#[wasm_bindgen]` crate into a scoped npm package with `wasm-pack`
    Wasm(WasmArgs),
}
