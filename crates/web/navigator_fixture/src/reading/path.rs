//! [`path`], the address a page shows.

use fundamental_test_browser::Page;
use tracing::instrument;

/// The page's address without its origin: its path and its query.
///
/// # Panics
/// When the page cannot be read.
#[instrument(skip(page))]
pub async fn path(page: &Page) -> String {
    page.eval("location.pathname + location.search")
        .await
        .expect("the address")
}
