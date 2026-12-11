//! The fixture app, served on loopback.

use fundamental::AnyError;
use fundamental::web::{
    CredentialSource, Document, Router, ServerConfig, ServerListener, WebListener, WebServer,
};
use tracing::field::Empty;
use tracing::{Span, info, instrument};

use crate::bundle::{BUNDLE, Bundle};
use crate::routes::routes;
use crate::sessions::{SESSION_COOKIE, Sessions};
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
        Self::serve(stand_in(), false)
            .await
            .unwrap_or_else(|error| panic!("the fixture app is not served: {error}"))
    }

    /// Serves the fixture with `bundle`, as [`Fixture::start`] does with the stand-in, answering
    /// why when it cannot. In `development` it is served as an app in development is.
    ///
    /// A reader whose [`SESSION_COOKIE`](crate::SESSION_COOKIE) holds
    /// [`READER`](crate::READER) is signed in.
    ///
    /// # Errors
    /// When a route cannot be registered or the server cannot listen.
    #[instrument(skip(bundle), fields(origin = Empty), err)]
    pub(crate) async fn serve(bundle: Bundle, development: bool) -> Result<Self, AnyError> {
        let router = routes(Router::<()>::new(), development)?;
        let router = Document::new()
            .bundle(BUNDLE)
            .install(bundle.serve(router))?;
        let config = ServerConfig::new(([127, 0, 0, 1], 0).into())
            .with_credential_source(CredentialSource::cookie(SESSION_COOKIE));
        let listener = WebServer::new(config, (), router)
            .with_verifier(Sessions)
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
