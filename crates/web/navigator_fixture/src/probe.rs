//! Watching a fixture page: what it said in its console, and how often a probe island read its
//! address, with waits for either to reach a count.

use std::time::Duration;

use fundamental_test_browser::Page;
use tokio::time::{Instant, sleep};
use tracing::instrument;

use crate::PROBE_PATH;

/// How long to wait for something the page is about to say or do.
const SOON: Duration = Duration::from_secs(5);

/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(50);

/// How many times the page logged exactly `line`.
#[instrument(skip(page))]
pub fn said(page: &Page, line: &str) -> usize {
    page.console()
        .iter()
        .filter(|logged| logged.text == line)
        .count()
}

/// How many times the probe `island` read its address.
#[instrument(skip(page))]
pub fn reads(page: &Page, island: &str) -> usize {
    let address = format!("{PROBE_PATH}?island={island}");
    page.requests()
        .iter()
        .filter(|request| request.url.ends_with(&address))
        .count()
}

/// Waits until the page has logged `line` exactly `times` times.
///
/// # Panics
/// When it has not within 5 seconds, with what the console holds.
#[instrument(skip(page))]
pub async fn until_said(page: &Page, line: &str, times: usize) {
    let what = format!("`{line}` logged {times} times");
    until(page, &what, || said(page, line) == times).await;
}

/// Waits until the probe `island` has read its address exactly `times` times.
///
/// # Panics
/// When it has not within 5 seconds, with what the console holds.
#[instrument(skip(page))]
pub async fn until_read(page: &Page, island: &str, times: usize) {
    let what = format!("{island} read {times} times");
    until(page, &what, || reads(page, island) == times).await;
}

/// Waits until `holds`, failing with `what` when it does not within [`SOON`].
async fn until(page: &Page, what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + SOON;
    while !holds() {
        assert!(
            Instant::now() < deadline,
            "{what} did not happen; the console: {:?}",
            page.console()
        );
        sleep(POLL).await;
    }
}
