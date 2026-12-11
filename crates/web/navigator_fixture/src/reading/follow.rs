//! [`follow`], clicking a link and waiting for the page it leads to.

use fundamental_test_browser::Page;
use tracing::instrument;

use crate::reading::shows;

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
///
/// # Panics
/// When the link cannot be clicked, and when the heading does not read `heading` within
/// [`UNTIL_SHOWN`](crate::UNTIL_SHOWN).
#[instrument(skip(page), fields(until_shown = ?crate::UNTIL_SHOWN))]
pub async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    shows(page, heading).await;
}
