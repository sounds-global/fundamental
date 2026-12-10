//! The island bundle the fixture serves, where an app serves its own.

use fundamental::web::Router;
use tokio::task::spawn_blocking;

use crate::real_bundle::RealBundle;
use crate::stand_in;

/// Where the bundle is served, and named by the document's island bootstrap.
pub(crate) const BUNDLE: &str = "/_fundamental/app.js";

/// Where the bundle's wasm is served; the bootstrap derives it from [`BUNDLE`].
pub(crate) const WASM: &str = "/_fundamental/app_bg.wasm";

/// The island bundle a test asks the fixture to be served with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Islands {
    /// A stand-in with no wasm, which records the name of each island it was asked to bring to
    /// life, in order, in `window.__standIn.hydrated`.
    StandIn,
    /// The real bundle: the fixture's islands crate compiled to wasm by the framework's build
    /// engine, once per test run.
    Real,
}

impl Islands {
    /// The bundle, ready to be served; the real one is built first if this run has not yet.
    ///
    /// # Panics
    /// When the real bundle cannot be built, naming what is missing or what failed.
    pub(crate) async fn ready(self) -> Bundle {
        match self {
            Self::StandIn => Bundle::StandIn,
            Self::Real => {
                let built = spawn_blocking(RealBundle::built)
                    .await
                    .unwrap_or_else(|error| {
                        panic!("the real island bundle's build ended: {error}")
                    });
                Bundle::Real(built.unwrap_or_else(|unbuilt| {
                    panic!("the fixture's real island bundle is not built: {unbuilt}")
                }))
            }
        }
    }
}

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
