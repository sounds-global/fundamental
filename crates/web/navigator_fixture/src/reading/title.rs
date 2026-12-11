//! [`title`], the title of a page's browser tab.

use fundamental_test_browser::Page;
use tracing::instrument;

/// The browser tab's title.
///
/// # Panics
/// When the page cannot be read.
#[instrument(skip(page))]
pub async fn title(page: &Page) -> String {
    page.eval("document.title").await.expect("the title")
}
