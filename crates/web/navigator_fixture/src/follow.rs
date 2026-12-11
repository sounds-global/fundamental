//! Following a link of a fixture page to the next page.

use std::time::Duration;

use fundamental_test_browser::Page;
use tracing::instrument;

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// `text` as a script's string literal.
///
/// # Panics
/// Never: a string always serialises as JSON.
pub fn literal(text: &str) -> String {
    serde_json::to_string(text).expect("a string as JSON")
}

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
///
/// # Panics
/// When the link cannot be clicked, and when the heading does not read `heading` within 15
/// seconds.
#[instrument(skip(page), fields(until_shown = ?UNTIL_SHOWN))]
pub async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    page.wait_for(
        &format!(
            "document.querySelector('h1')?.textContent === {}",
            literal(heading)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the new page is shown");
}
