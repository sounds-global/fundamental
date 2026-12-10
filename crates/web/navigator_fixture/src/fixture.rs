//! The fixture app served on loopback, and the bounded harness a browser test drives it in.

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::Duration;

use fundamental::AnyError;
use fundamental::web::{Document, Router, ServerConfig, ServerListener, WebListener, WebServer};
use fundamental_test_browser::{Browser, Page};
use futures::FutureExt;

use crate::stand_in;

/// How long one browser test may take, from its first step to its last.
pub const BUDGET: Duration = Duration::from_secs(60);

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
    pub async fn start() -> Self {
        Self::serve()
            .await
            .unwrap_or_else(|error| panic!("the fixture app is not served: {error}"))
    }

    async fn serve() -> Result<Self, AnyError> {
        let router = crate::pages::register_pages(Router::<()>::new())?;
        let router = Document::new()
            .bundle(stand_in::BUNDLE)
            .install(stand_in::serve(router))?;
        let config = ServerConfig::new(([127, 0, 0, 1], 0).into());
        let listener = WebServer::new(config, (), router).serve().await?;
        let origin = format!("http://{}", listener.local_addr());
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
    pub async fn stop(self) {
        self.listener
            .stop()
            .await
            .unwrap_or_else(|error| panic!("the fixture app did not stop: {error}"));
    }
}

/// Runs `test` against a fresh fixture in a page of its own, within [`BUDGET`].
///
/// The page's browser context and the fixture's server end whether `test` passes, fails or
/// runs out of time; then its failure, or the timeout, is raised.
///
/// # Panics
/// When the browser cannot be reached, when `test` panics, and when it overruns [`BUDGET`].
pub async fn in_the_browser(test: impl AsyncFnOnce(&Page, &Fixture)) {
    let browser = Browser::connect().await.expect("the test browser");
    let page = browser.page().await.expect("a page of its own");
    let fixture = match Fixture::serve().await {
        Ok(fixture) => fixture,
        Err(error) => {
            let _ = page.close().await;
            panic!("the fixture app is not served: {error}");
        }
    };
    let outcome = tokio::time::timeout(
        BUDGET,
        AssertUnwindSafe(test(&page, &fixture)).catch_unwind(),
    )
    .await;
    let closed = page.close().await;
    fixture.stop().await;
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(failure)) => resume_unwind(failure),
        Err(_) => panic!("the test did not finish within {BUDGET:?}"),
    }
    closed.expect("the page's browser context closes");
}
