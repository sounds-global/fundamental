//! The fixture app, served on loopback.

use fundamental::AnyError;
use fundamental::web::{Document, Router, ServerConfig, ServerListener, WebListener, WebServer};
use tracing::field::Empty;
use tracing::{Span, info, instrument};

use crate::routes::routes;
use crate::stand_in;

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
    /// When the fixture cannot be served, which no test can go on from.
    #[instrument]
    pub async fn start() -> Self {
        Self::serve()
            .await
            .unwrap_or_else(|error| panic!("the fixture app is not served: {error}"))
    }

    /// Serves the fixture, as [`Fixture::start`] does, answering why when it cannot.
    ///
    /// # Errors
    /// When a route cannot be registered or the server cannot listen.
    ///
    /// # Panics
    /// When an island's server render carries no component id, which every `#[island]` writes.
    #[instrument(fields(origin = Empty), err)]
    pub(crate) async fn serve() -> Result<Self, AnyError> {
        let router = routes(Router::<()>::new())?;
        let router = Document::new()
            .bundle(stand_in::BUNDLE)
            .install(stand_in::serve(router))?;
        let config = ServerConfig::new(([127, 0, 0, 1], 0).into());
        let listener = WebServer::new(config, (), router).serve().await?;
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
