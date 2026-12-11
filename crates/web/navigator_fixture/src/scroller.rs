//! What scrolls on a fixture page, and reading and setting how far down it is.

use fundamental_test_browser::Page;

/// Something on the page that scrolls, by the script that names it.
pub struct Scroller {
    target: &'static str,
}

impl Scroller {
    /// The script that reads how far down it is scrolled, in whole pixels: the window's
    /// `scrollY`, an element's `scrollTop`.
    #[must_use]
    pub fn offset_script(&self) -> String {
        let target = self.target;
        format!("Math.round(({target}).scrollY ?? ({target}).scrollTop)")
    }
}

/// The window, which scrolls on `/long` and `/longer`.
pub const WINDOW: Scroller = Scroller { target: "window" };

/// The content pane of the fixed shell, which scrolls on `/pane/one` and `/pane/two`.
pub const PANE: Scroller = Scroller {
    target: "document.querySelector('.pane')",
};

/// The sidebar of the fixed shell, which scrolls on its own.
pub const SIDEBAR: Scroller = Scroller {
    target: "document.querySelector('.pane-sidebar')",
};

/// How far down `scroller` is scrolled.
///
/// # Panics
/// When the page cannot be read.
pub async fn offset(page: &Page, scroller: &Scroller) -> i64 {
    page.eval(&scroller.offset_script())
        .await
        .expect("the scroll offset")
}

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

/// Scrolls down to the link at the end of the page (`#onward`), at once, as a person does before
/// following it, and answers how far down `scroller` is then.
///
/// # Panics
/// When the page cannot be scrolled, and when `scroller` is not scrolled down after.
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
