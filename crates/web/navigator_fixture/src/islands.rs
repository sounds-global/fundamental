//! [`Islands`], the island bundle a test asks the fixture to be served with.

use tokio::task::spawn_blocking;
use tracing::instrument;

use crate::bundle::Bundle;
use crate::real_bundle::RealBundle;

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
    #[instrument]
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
