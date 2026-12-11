//! [`requests_since`], the requests a page made after a point a test took.

use fundamental_test_browser::{Page, SeenRequest};
use tracing::instrument;

/// The requests the page made after its first `before`, in the order they were sent: a test
/// takes `before` as `page.requests().len()` before it acts.
#[must_use]
#[instrument(skip(page))]
pub fn requests_since(page: &Page, before: usize) -> Vec<SeenRequest> {
    page.requests().into_iter().skip(before).collect()
}
