//! Scroll behaves as on a page load: a new page starts at the top, and Back and Forward bring
//! the person to the place they had scrolled to. It holds where the window scrolls (`/long`,
//! `/longer`) and where the content scrolls in a pane inside a fixed shell (`/pane/one`,
//! `/pane/two`), whose sidebar keeps its own scroll offset throughout. Every page here asks for
//! smooth scrolling in its CSS, and every place is still reached at once.

use fundamental_navigator_fixture::{
    Fixture, UNTIL_SHOWN, assert_no_console_error, follow, in_the_browser, literal, open, shows,
};
use fundamental_test_browser::Page;

/// Something on the page that scrolls, by the script that names it.
struct Scroller {
    target: &'static str,
}

impl Scroller {
    /// The script that reads how far down it is scrolled, in whole pixels: the window's
    /// `scrollY`, an element's `scrollTop`.
    fn offset_script(&self) -> String {
        let target = self.target;
        format!("Math.round(({target}).scrollY ?? ({target}).scrollTop)")
    }
}

/// The window, which scrolls on `/long` and `/longer`.
const WINDOW: Scroller = Scroller { target: "window" };

/// The content pane of the fixed shell, which scrolls on `/pane/one` and `/pane/two`.
const PANE: Scroller = Scroller {
    target: "document.querySelector('.pane')",
};

/// The sidebar of the fixed shell, which scrolls on its own.
const SIDEBAR: Scroller = Scroller {
    target: "document.querySelector('.pane-sidebar')",
};

/// How many frames showing a page are looked at once it is shown: more than a smooth scroll
/// would take to start moving.
const FRAMES: usize = 20;

/// How far down `scroller` is scrolled.
async fn offset(page: &Page, scroller: &Scroller) -> i64 {
    page.eval(&scroller.offset_script())
        .await
        .expect("the scroll offset")
}

/// Scrolls `scroller` to the offset `to` at once, as a person's wheel does.
async fn scroll(page: &Page, scroller: &Scroller, to: i64) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ {}.scrollTo({{ top: {to}, behavior: 'instant' }}); return true; }})()",
            scroller.target
        ))
        .await
        .expect("the page scrolls");
    assert_eq!(offset(page, scroller).await, to, "scrolled to {to}");
}

/// Scrolls down to the link at the end of the page, at once, as a person does before following
/// it, and answers how far down `scroller` is then.
async fn scroll_to_the_link(page: &Page, scroller: &Scroller) -> i64 {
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

/// Opens the fixed shell's page at `path`, and checks that its window cannot scroll.
async fn open_in_the_pane(page: &Page, fixture: &Fixture, path: &str) {
    open(page, fixture, path).await;
    let fixed: bool = page
        .eval("document.scrollingElement.scrollHeight <= window.innerHeight")
        .await
        .expect("the window's height");
    assert!(fixed, "the window of the fixed shell does not scroll");
}

/// Takes the history one `step` (`back` or `forward`), as the browser's button does, and waits
/// until the page's heading reads `heading`.
async fn step(page: &Page, step: &str, heading: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ history.{step}(); return true; }})()"))
        .await
        .expect("the history steps");
    shows(page, heading).await;
}

/// Starts writing down, in every frame the page draws from now, its heading and how far down
/// `scroller` is.
async fn watch_frames(page: &Page, scroller: &Scroller) {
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
async fn frames_showing(page: &Page, heading: &str) -> Vec<i64> {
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
async fn every_frame_at(page: &Page, heading: &str, offset: i64) {
    let offsets = frames_showing(page, heading).await;
    assert!(
        offsets.iter().all(|top| *top == offset),
        "{heading} is shown at {offset} from its first frame: {offsets:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_page_starts_at_the_top_of_the_window() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        scroll_to_the_link(page, &WINDOW).await;
        watch_frames(page, &WINDOW).await;
        follow(page, "#onward", "Longer").await;
        every_frame_at(page, "Longer", 0).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_page_starts_at_the_top_of_the_content_pane() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_in_the_pane(page, fixture, "/pane/one").await;
        scroll_to_the_link(page, &PANE).await;
        watch_frames(page, &PANE).await;
        follow(page, "#onward", "Pane two").await;
        every_frame_at(page, "Pane two", 0).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_returns_to_the_place_left_in_the_window() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        let left = scroll_to_the_link(page, &WINDOW).await;
        follow(page, "#onward", "Longer").await;
        scroll(page, &WINDOW, 400).await;
        watch_frames(page, &WINDOW).await;
        step(page, "back", "Long").await;
        every_frame_at(page, "Long", left).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn forward_returns_to_the_place_left_in_the_window() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        scroll_to_the_link(page, &WINDOW).await;
        follow(page, "#onward", "Longer").await;
        scroll(page, &WINDOW, 400).await;
        step(page, "back", "Long").await;
        watch_frames(page, &WINDOW).await;
        step(page, "forward", "Longer").await;
        every_frame_at(page, "Longer", 400).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_returns_to_the_place_left_in_the_content_pane() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_in_the_pane(page, fixture, "/pane/one").await;
        let left = scroll_to_the_link(page, &PANE).await;
        follow(page, "#onward", "Pane two").await;
        scroll(page, &PANE, 400).await;
        watch_frames(page, &PANE).await;
        step(page, "back", "Pane one").await;
        every_frame_at(page, "Pane one", left).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn forward_returns_to_the_place_left_in_the_content_pane() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_in_the_pane(page, fixture, "/pane/one").await;
        scroll_to_the_link(page, &PANE).await;
        follow(page, "#onward", "Pane two").await;
        scroll(page, &PANE, 400).await;
        step(page, "back", "Pane one").await;
        watch_frames(page, &PANE).await;
        step(page, "forward", "Pane two").await;
        every_frame_at(page, "Pane two", 400).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sidebar_keeps_its_own_scroll_offset() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_in_the_pane(page, fixture, "/pane/one").await;
        scroll(page, &SIDEBAR, 120).await;
        scroll_to_the_link(page, &PANE).await;
        follow(page, "#onward", "Pane two").await;
        assert_eq!(offset(page, &SIDEBAR).await, 120, "after a link");
        scroll(page, &PANE, 400).await;
        step(page, "back", "Pane one").await;
        assert_eq!(offset(page, &SIDEBAR).await, 120, "after Back");
        step(page, "forward", "Pane two").await;
        assert_eq!(offset(page, &SIDEBAR).await, 120, "after Forward");
        assert_no_console_error(page);
    })
    .await;
}
