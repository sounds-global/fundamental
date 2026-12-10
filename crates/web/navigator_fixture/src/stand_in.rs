//! The stand-in for the island bundle, served where an app serves its bundle and wasm.

use fundamental::web::{Router, StaticAsset};

use crate::islands::components;

/// Where the bundle is served, and named by the document's island bootstrap.
pub(crate) const BUNDLE: &str = "/_fundamental/app.js";

/// Where the bundle's wasm is served; the bootstrap derives it from [`BUNDLE`].
const WASM: &str = "/_fundamental/app_bg.wasm";

/// The module, before the fixture's islands are appended.
const MODULE: &str = include_str!("stand_in.js");

/// `router`, serving the stand-in at [`BUNDLE`] and an empty wasm beside it.
///
/// # Panics
/// When an island's server render carries no component id, which every `#[island]` writes.
pub(crate) fn serve<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router
        .static_asset(
            BUNDLE,
            StaticAsset::typed(module().into_bytes(), "text/javascript; charset=utf-8"),
        )
        .static_asset(WASM, StaticAsset::typed(Vec::new(), "application/wasm"))
}

/// The stand-in module, with an export for each of the fixture's islands.
fn module() -> String {
    let exports: String = components()
        .into_iter()
        .map(|(name, id)| format!("export const {id} = island(\"{name}\");\n"))
        .collect();
    format!("{MODULE}\n{exports}")
}
