//! Where a fixture page was scrolled in the frames that showed it.

use fundamental_test_browser::Page;

use crate::{UNTIL_SHOWN, literal};

/// How many frames showing a page are looked at once it is shown: more than a smooth scroll
/// would take to start moving.
pub const FRAMES: usize = 20;

/// How far down the watched scroller was in each of the first [`FRAMES`] frames that showed
/// the page headed `heading`.
///
/// # Panics
/// When the page does not draw that many frames within [`UNTIL_SHOWN`].
pub async fn frames_showing(page: &Page, heading: &str) -> Vec<i64> {
    let showing = format!(
        "window.__frames.filter(([heading]) => heading === {}).map(([, top]) => top)",
        literal(heading)
    );
    page.wait_for(&format!("{showing}.length >= {FRAMES}"), UNTIL_SHOWN)
        .await
        .expect("the page is drawn");
    let offsets: Vec<i64> = page
        .eval(&format!("{showing}.slice(0, {FRAMES})"))
        .await
        .expect("the frames drawn");
    offsets
}
