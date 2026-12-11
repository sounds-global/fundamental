//! Where a fixture page is scrolled, and where it was in each frame the page drew.

use serde_json::json;

use fundamental_test_browser::Page;

use crate::{UNTIL_SHOWN, literal};

/// Something on the page that scrolls, by the script that names it.
pub struct Scroller {
    /// The script that names it: `window`, or an element.
    pub target: &'static str,
}

impl Scroller {
    /// The script that reads how far down it is scrolled, in whole pixels: the window's
    /// `scrollY`, an element's `scrollTop`.
    #[must_use]
    pub fn offset_script(&self) -> String {
        let target = self.target;
        format!("Math.round(({target}).scrollY ?? ({target}).scrollTop)")
    }

    /// The script that reads where the top of what it shows is, in the viewport: `0` for the
    /// window, an element's own top edge.
    #[must_use]
    pub fn top_script(&self) -> String {
        let target = self.target;
        format!("(({target}).getBoundingClientRect?.().top ?? 0)")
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

/// How many frames showing a page are looked at once it is shown: more than a smooth scroll
/// would take to start moving.
pub const FRAMES: usize = 20;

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

/// Tells the page the person asked for reduced motion, as their system setting does.
///
/// # Panics
/// When the browser refuses.
pub async fn reduce_motion(page: &Page) {
    page.call(
        "Emulation.setEmulatedMedia",
        json!({ "features": [{ "name": "prefers-reduced-motion", "value": "reduce" }] }),
    )
    .await
    .expect("the browser emulates reduced motion");
}

/// Starts writing down, in every frame the page draws from now, its heading and how far down
/// `scroller` is.
///
/// # Panics
/// When the page cannot be read.
pub async fn watch_frames(page: &Page, scroller: &Scroller) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ window.__frames = []; const draw = () => {{ \
               window.__frames.push([document.querySelector('h1')?.textContent ?? '', {}]); \
               requestAnimationFrame(draw); }}; \
             requestAnimationFrame(draw); return true; }})()",
            scroller.offset_script()
        ))
        .await
        .expect("the frames are watched");
}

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

/// Asserts that every frame that showed `heading` showed it at `offset`.
///
/// # Panics
/// When a frame showed it elsewhere.
pub async fn every_frame_at(page: &Page, heading: &str, offset: i64) {
    let offsets = frames_showing(page, heading).await;
    assert!(
        offsets.iter().all(|top| *top == offset),
        "{heading} is shown at {offset} from its first frame: {offsets:?}"
    );
}
