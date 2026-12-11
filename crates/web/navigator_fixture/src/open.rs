//! Opening a fixture page and waiting until its islands are live.

use fundamental_test_browser::Page;
use tracing::instrument;

use crate::fixture::Fixture;
use crate::until_live::{UNTIL_HYDRATED, until_live};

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
    until_live(page).await;
}
