//! Scrolling something on a fixture page, as a person's wheel does.

use fundamental_test_browser::Page;

use crate::{Scroller, offset};

/// Scrolls `scroller` to the offset `to` at once, as a person's wheel does.
///
/// # Panics
/// When the page cannot be scrolled there.
pub async fn scroll(page: &Page, scroller: &Scroller, to: i64) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ {}.scrollTo({{ top: {to}, behavior: 'instant' }}); return true; }})()",
            scroller.target
        ))
        .await
        .expect("the page scrolls");
    assert_eq!(offset(page, scroller).await, to, "scrolled to {to}");
}
