//! Scrolling something on a fixture page, as a person's wheel does.


use crate::{Scroller, offset};

/// When the page cannot be scrolled there.
//! Scrolling something on a fixture page to an offset.

use fundamental_test_browser::Page;

use crate::offset::offset;
use crate::scroller::Scroller;

/// Scrolls `scroller` to the offset `to` at once, as a person's wheel does.
///
/// # Panics
/// When the page cannot be scrolled, and when it is not at `to` after.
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
