//! Marking the window of a fixture page, to tell later whether a navigation loaded the page
//! whole.

use fundamental_test_browser::Page;
use tracing::instrument;

/// Puts a mark on the window: a property of the window itself, which a navigation that swaps the
/// content keeps and a full page load does not carry over.
///
/// # Panics
/// When the page cannot be written to.
#[instrument(skip(page))]
pub async fn mark_the_window(page: &Page) {
    let _: bool = page
        .eval("(() => { window.__stayed = true; return true; })()")
        .await
        .expect("the window is marked");
}
