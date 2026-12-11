//! Something on a fixture page that scrolls, and the ones its pages have.

    /// The script that names it: `window`, or an element.


    /// The script that reads where the top of what it shows is, in the viewport: `0` for the
    /// window, an element's own top edge.
    pub fn top_script(&self) -> String {
        format!("(({target}).getBoundingClientRect?.().top ?? 0)")



//! What scrolls on a fixture page, by the script that names it.

/// Something on the page that scrolls, by the script that names it.
pub struct Scroller {
    pub(crate) target: &'static str,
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
