//! Following a link in a fixture page, or stepping its history Back or Forward, and waiting until
//! the page it leads to is shown.

use std::time::Duration;

use fundamental_test_browser::Page;
use tracing::instrument;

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
#[instrument(skip(page), fields(until_shown = ?UNTIL_SHOWN))]
pub async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    shows(page, heading).await;
}

/// Takes the history one `step` (`back` or `forward`), as the browser's button does, and waits
/// until the page's heading reads `heading`.
///
/// # Panics
/// When the history cannot be stepped, and when the heading does not read `heading` within
/// [`UNTIL_SHOWN`].
pub async fn step(page: &Page, step: &str, heading: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ history.{step}(); return true; }})()"))
        .await
        .expect("the history steps");
    shows(page, heading).await;
}
