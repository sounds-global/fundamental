//! [`step`], taking the history Back or Forward and waiting for the page it shows.

use fundamental_test_browser::Page;
use tracing::instrument;

use crate::reading::shows;

/// Takes the history one `step` (`back` or `forward`), as the browser's button does, and waits
/// until the page's heading reads `heading`.
///
/// # Panics
/// When the history cannot be stepped, and when the heading does not read `heading` within
/// [`UNTIL_SHOWN`](crate::UNTIL_SHOWN).
#[instrument(skip(page))]
pub async fn step(page: &Page, step: &str, heading: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ history.{step}(); return true; }})()"))
        .await
        .expect("the history steps");
    shows(page, heading).await;
}
