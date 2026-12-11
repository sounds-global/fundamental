//! Scrolling down to the link at the end of a long fixture page.

use fundamental_test_browser::Page;

use crate::{Scroller, offset};

/// Scrolls down to the link at the end of the page (`#onward`), at once, as a person does
/// before following it, and answers how far down `scroller` is then.
///
/// # Panics
/// When the page cannot be scrolled, or `scroller` is still at the top.
pub async fn scroll_to_the_link(page: &Page, scroller: &Scroller) -> i64 {
    let _: bool = page
        .eval(
            "(() => { document.querySelector('#onward')\
             .scrollIntoView({ block: 'center', behavior: 'instant' }); return true; })()",
        )
        .await
        .expect("the page scrolls to its link");
    let down = offset(page, scroller).await;
    assert!(down > 0, "the page is scrolled down to its link");
    down
}
