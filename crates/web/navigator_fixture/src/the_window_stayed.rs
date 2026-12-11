//! Reading whether the window of a fixture page is still the window a test marked.

use fundamental_test_browser::Page;
use tracing::instrument;

/// Whether the window is the one [`mark_the_window`](crate::mark_the_window()) marked: true after
/// a navigation that swapped the content, false after a full page load.
///
/// # Panics
/// When the page cannot be read.
#[instrument(skip(page))]
pub async fn the_window_stayed(page: &Page) -> bool {
    page.eval("window.__stayed === true")
        .await
        .expect("the window is read")
}
