//! [`Bundle`], the island bundle the fixture serves, where an app serves its own.

use fundamental::web::Router;

use crate::real_bundle::RealBundle;
use crate::stand_in;

/// Where the bundle is served, and named by the document's island bootstrap.
pub(crate) const BUNDLE: &str = "/_fundamental/app.js";

/// Where the bundle's wasm is served; the bootstrap derives it from [`BUNDLE`].
pub(crate) const WASM: &str = "/_fundamental/app_bg.wasm";

/// An island bundle ready to be served.
pub(crate) enum Bundle {
    /// The stand-in.
    StandIn,
    /// The real bundle, built in this run.
    Real(&'static RealBundle),
}

impl Bundle {
    /// `router`, serving this bundle at [`BUNDLE`] and its wasm at [`WASM`].
    ///
    /// # Panics
    /// For the stand-in, when an island's server render carries no component id, which every
    /// `#[island]` writes.
    pub(crate) fn serve<S>(&self, router: Router<S>) -> Router<S>
    where
        S: Clone + Send + Sync + 'static,
    {
        match self {
            Self::StandIn => stand_in::serve(router),
            Self::Real(bundle) => bundle.serve(router),
        }
    }
}
