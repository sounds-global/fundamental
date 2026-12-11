//! [`shows`], waiting until a page's heading reads what a test expects.

use fundamental_test_browser::Page;
use tracing::instrument;

use crate::reading::{UNTIL_SHOWN, literal};

/// Waits until the page's heading reads `heading`.
///
/// # Panics
/// When the heading does not read `heading` within [`UNTIL_SHOWN`].
#[instrument(skip(page), fields(until_shown = ?UNTIL_SHOWN))]
pub async fn shows(page: &Page, heading: &str) {
    page.wait_for(
        &format!(
            "document.querySelector('h1')?.textContent === {}",
            literal(heading)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page is shown");
}
