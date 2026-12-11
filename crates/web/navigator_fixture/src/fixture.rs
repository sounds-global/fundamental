//! The fixture app, served on loopback.

use fundamental::AnyError;
use fundamental::web::{Document, Router, ServerConfig, ServerListener, WebListener, WebServer};
use tracing::field::Empty;
use tracing::{Span, info, instrument};

use crate::PageState;
use crate::bundle::{BUNDLE, Bundle};
use crate::routes::routes;
use crate::stand_in::stand_in;

/// The fixture app, served by the real router on a loopback port the system picked.
pub struct Fixture {
    listener: WebListener,
    origin: String,
}

impl Fixture {
    /// Serves the fixture: its generated pages in their layouts, the navigator and the island
    /// bootstrap that every document loads, and the stand-in bundle.
    ///
    /// # Panics
    /// When the fixture cannot be served, which no test can go on from, and when an island's
    /// server render carries no component id, which every `#[island]` writes.
    #[instrument]
    pub async fn start() -> Self {
        Self::serve(stand_in())
            .await
            .unwrap_or_else(|error| panic!("the fixture app is not served: {error}"))
    }

    /// Serves the fixture with `bundle`, as [`Fixture::start`] does with the stand-in, answering
    /// why when it cannot.
    ///
    /// # Errors
    /// When a route cannot be registered or the server cannot listen.
    #[instrument(skip(bundle), fields(origin = Empty), err)]
    pub(crate) async fn serve(bundle: Bundle) -> Result<Self, AnyError> {
        let router = routes(Router::<PageState>::new())?;
        let router = Document::new()
            .bundle(BUNDLE)
            .install(bundle.serve(router))?;
        let config = ServerConfig::new(([127, 0, 0, 1], 0).into());
        let listener = WebServer::new(config, PageState::default(), router)
            .serve()
            .await?;
        let origin = format!("http://{}", listener.local_addr());
        Span::current().record("origin", origin.as_str());
        info!("the fixture app is served");
        Ok(Self { listener, origin })
    }

    /// The fixture's address for `path`, which starts with `/`.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    /// Stops serving.
    ///
    /// # Panics
    /// When the server does not stop cleanly.
    #[instrument(skip(self), fields(origin = %self.origin))]
    pub async fn stop(self) {
        self.listener
            .stop()
            .await
            .unwrap_or_else(|error| panic!("the fixture app did not stop: {error}"));
        info!("the fixture app stopped");
    }
}
