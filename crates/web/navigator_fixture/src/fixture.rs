//! The fixture app, served on loopback.

use fundamental::AnyError;
use fundamental::web::{
    Document, Router, ServerConfig, ServerListener, StaticExport, StaticExportReport, WebListener,
    WebServer,
};
use tracing::field::Empty;
use tracing::{Span, info, instrument};

use crate::bundle::{BUNDLE, Bundle};
use crate::islands::Islands;
use crate::routes::routes;
use crate::stand_in::stand_in;

/// The fixture app, served by the real router on a loopback port the system picked.
pub struct Fixture {
    listener: WebListener,
    origin: String,
}

impl Fixture {
    /// Serves the fixture: its generated pages in their layouts, the island bootstrap that every
    /// document loads, and the stand-in bundle.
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
        let router = router(bundle)?;
        let config = ServerConfig::new(([127, 0, 0, 1], 0).into());
        let listener = WebServer::new(config, (), router).serve().await?;
        let origin = format!("http://{}", listener.local_addr());
        Span::current().record("origin", origin.as_str());
        info!("the fixture app is served");
        Ok(Self { listener, origin })
    }

    /// Writes the fixture as a static site, as `fun export` writes an app: every page its
    /// router serves, with the stand-in bundle beside them.
    ///
    /// # Errors
    /// When a route cannot be registered, or what [`StaticExport::write`] refuses.
    #[instrument(skip(export), fields(out = %export.out_dir().display()), err)]
    pub async fn export(export: &StaticExport) -> Result<StaticExportReport, AnyError> {
        Ok(export.write(&router(stand_in())?, &()).await?)
    }

    /// Writes the fixture as a static site, as [`Fixture::export`] does, with `islands` as
    /// the bundle beside its pages: the real one for a site a browser is to navigate.
    ///
    /// # Errors
    /// When a route cannot be registered, or what [`StaticExport::write`] refuses.
    ///
    /// # Panics
    /// When the real bundle cannot be built, as [`in_the_browser_with`](crate::in_the_browser_with)
    /// does.
    #[instrument(skip(export), fields(out = %export.out_dir().display()), err)]
    pub async fn export_with(
        islands: Islands,
        export: &StaticExport,
    ) -> Result<StaticExportReport, AnyError> {
        let bundle = islands.ready().await;
        Ok(export.write(&router(bundle)?, &()).await?)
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

/// The router the fixture is served and exported through: its routes in the document that
/// loads `bundle`, which it serves too.
fn router(bundle: Bundle) -> Result<Router<()>, AnyError> {
    let router = routes(Router::<()>::new())?;
    Ok(Document::new()
        .bundle(BUNDLE)
        .install(bundle.serve(router))?)
}
