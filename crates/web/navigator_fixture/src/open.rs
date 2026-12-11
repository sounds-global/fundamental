//! Opening a fixture page and waiting until its islands are live.

use std::time::Duration;

use fundamental_test_browser::Page;
use tracing::instrument;

use crate::fixture::Fixture;

/// True once every island of the page is live: the island bootstrap sets `data-hydration` on
/// the root element to `complete`.
const HYDRATED: &str = "document.documentElement.dataset.hydration === 'complete'";

/// How long a page's islands have to come to life once it has loaded.
const UNTIL_HYDRATED: Duration = Duration::from_secs(15);

/// Opens the fixture's page at `path` in `page` and waits until its islands are live.
///
/// # Panics
/// When the page does not load, and when its islands are not live within 15 seconds, with
/// the hydration state the page declared and what its console holds.
#[instrument(skip(page, fixture), fields(until_hydrated = ?UNTIL_HYDRATED))]
pub async fn open(page: &Page, fixture: &Fixture, path: &str) {
    if let Err(error) = page.goto(&fixture.url(path)).await {
        panic!("the page at {path} loads: {error:?}");
    }
    if let Err(error) = page.wait_for(HYDRATED, UNTIL_HYDRATED).await {
        let declared: Option<String> = page
            .eval("document.documentElement.dataset.hydration")
            .await
            .unwrap_or_default();
        panic!(
            "hydration of {path} did not complete, it is {declared:?}: {error:?}; console: {:?}",
            page.console()
        );
    }
}
