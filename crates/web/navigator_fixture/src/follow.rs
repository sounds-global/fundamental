//! Following a link in a fixture page and waiting until the page it leads to is shown.

use std::time::Duration;

use fundamental_test_browser::Page;

/// How long a navigation has to show its page.
pub const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// `text` as a script's string literal.
///
/// # Panics
/// Never: a string always serialises as JSON.
#[must_use]
pub fn literal(text: &str) -> String {
    serde_json::to_string(text).expect("a string as JSON")
}

/// Waits until the page's heading reads `heading`.
///
/// # Panics
/// When the heading does not read `heading` within [`UNTIL_SHOWN`].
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

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
///
/// # Panics
/// When the link cannot be clicked, and when the heading does not read `heading` within
/// [`UNTIL_SHOWN`].
pub async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    shows(page, heading).await;
}
