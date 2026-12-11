//! Waiting until a fixture page loaded whole has its islands live.

use std::time::Duration;

use fundamental_test_browser::Page;
use tracing::instrument;

/// True once every island of the page is live: the island bootstrap sets `data-hydration` on
/// the root element to `complete`.
const HYDRATED: &str = "document.documentElement.dataset.hydration === 'complete'";

/// How long a page's islands have to come to life once it has loaded.
pub(crate) const UNTIL_HYDRATED: Duration = Duration::from_secs(15);

/// Waits until the islands of the page loaded whole in `page` are live: after [`open`], and
/// after a load a test causes itself (a reload, Back from another site).
///
/// [`open`]: crate::open
///
/// # Panics
/// When its islands are not live within 15 seconds.
#[instrument(skip(page), fields(until_hydrated = ?UNTIL_HYDRATED))]
pub async fn until_live(page: &Page) {
    page.wait_for(HYDRATED, UNTIL_HYDRATED)
        .await
        .expect("hydration completes");
}
