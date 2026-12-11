//! How far down something on a fixture page is scrolled.


use crate::Scroller;

//! Reading how far down something on a fixture page is scrolled.

use fundamental_test_browser::Page;

use crate::scroller::Scroller;

/// How far down `scroller` is scrolled.
///
/// # Panics
/// When the page cannot be read.
pub async fn offset(page: &Page, scroller: &Scroller) -> i64 {
    page.eval(&scroller.offset_script())
        .await
        .expect("the scroll offset")
}
