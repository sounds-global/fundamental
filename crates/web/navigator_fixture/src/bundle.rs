//! [`Bundle`], the island bundle the fixture serves, where an app serves its own.

use std::borrow::Cow;

use fundamental::web::{Router, StaticAsset};

/// Where the bundle is served, and named by the document's island bootstrap.
pub(crate) const BUNDLE: &str = "/_fundamental/app.js";

/// Where the bundle's wasm is served; the bootstrap derives it from [`BUNDLE`].
pub(crate) const WASM: &str = "/_fundamental/app_bg.wasm";

/// The content type the bundle's module is served with.
const MODULE_TYPE: &str = "text/javascript; charset=utf-8";

/// The content type the bundle's wasm is served with.
const WASM_TYPE: &str = "application/wasm";

/// An island bundle ready to be served: its module and the wasm that sits beside it.
pub(crate) struct Bundle {
    module: Cow<'static, [u8]>,
    wasm: Cow<'static, [u8]>,
}

impl Bundle {
    /// The bundle of `module` and `wasm`.
    pub(crate) fn new(
        module: impl Into<Cow<'static, [u8]>>,
        wasm: impl Into<Cow<'static, [u8]>>,
    ) -> Self {
        Self {
            module: module.into(),
            wasm: wasm.into(),
        }
    }

    /// `router`, serving this bundle's module at [`BUNDLE`] and its wasm at [`WASM`].
    pub(crate) fn serve<S>(&self, router: Router<S>) -> Router<S>
    where
        S: Clone + Send + Sync + 'static,
    {
        router
            .static_asset(
                BUNDLE,
                StaticAsset::typed(self.module.to_vec(), MODULE_TYPE),
            )
            .static_asset(WASM, StaticAsset::typed(self.wasm.to_vec(), WASM_TYPE))
    }
}
