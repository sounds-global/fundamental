//! A link to a section opens its page there: the section is at the top of the page's scroll
//! container, below the page's `scroll-padding-top`, reached by the browser's own scrolling, so
//! the page's CSS and the person's reduced-motion setting decide the motion. A section of the
//! page on screen is scrolled to without a request, and Back and Forward step between the place
//! before and the section. A fragment that names no element by its id opens the page at the top.
//! It holds where the window scrolls (`/long`, `/longer`) and where the content scrolls in a
//! pane inside a fixed shell (`/pane/one`, `/pane/two`).

use fundamental_navigator_fixture::{
    Fixture, PANE, Scroller, UNTIL_SHOWN, WINDOW, assert_no_console_error, every_frame_at, follow,
    frames_showing, in_the_browser, offset, open, reduce_motion, scroll, step, watch_frames,
};
use fundamental_test_browser::Page;

/// What each fixture page keeps free above a section it scrolls to: its `scroll-padding-top`.
const PADDING: i64 = 48;

/// Waits until the address names `#part-3` and that section is at the top of what `scroller`
/// shows, below the page's padding.
async fn at_part_three(page: &Page, scroller: &Scroller) {
    page.wait_for(
        &format!(
            "location.hash === '#part-3' && Math.abs(document.getElementById('part-3')\
             .getBoundingClientRect().top - {} - {PADDING}) < 1",
            scroller.top_script()
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("part 3 is at the top, below the page's padding");
}

/// Waits until the address names no fragment and `scroller` is `at` again.
async fn back_at(page: &Page, scroller: &Scroller, at: i64) {
    page.wait_for(
        &format!(
            "location.hash === '' && {} === {at}",
            scroller.offset_script()
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page is back where it was, at no fragment");
}

/// Activates the link `selector` where it is, as a keyboard's Enter does, without scrolling to
/// it first.
async fn activate(page: &Page, selector: &str) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ document.querySelector('{selector}').click(); return true; }})()"
        ))
        .await
        .expect("the link is activated");
}

/// Scrolls the window down to the link at the end of the page, at once, and answers how far
/// down it is then.
async fn scroll_to_the_end(page: &Page) -> i64 {
    let _: bool = page
        .eval(
            "(() => { document.querySelector('#onward')\
             .scrollIntoView({ block: 'center', behavior: 'instant' }); return true; })()",
        )
        .await
        .expect("the page scrolls to its link");
    offset(page, &WINDOW).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_opens_another_page_at_its_section() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        reduce_motion(page).await;
        follow(page, "#to-there", "Long").await;
        at_part_three(page, &WINDOW).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_opens_another_page_at_its_section_in_the_content_pane() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/pane/one").await;
        reduce_motion(page).await;
        follow(page, "#to-there", "Pane two").await;
        at_part_three(page, &PANE).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_section_of_the_page_on_screen_makes_no_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        reduce_motion(page).await;
        let before = page.requests().len();
        activate(page, "#to-here").await;
        at_part_three(page, &WINDOW).await;
        let requests: Vec<_> = page.requests().into_iter().skip(before).collect();
        assert!(requests.is_empty(), "{requests:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_section_of_the_content_pane_on_screen_is_scrolled_to() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/pane/one").await;
        reduce_motion(page).await;
        activate(page, "#to-here").await;
        at_part_three(page, &PANE).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_from_a_section_of_the_page_returns_to_the_place_before() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        reduce_motion(page).await;
        scroll(page, &WINDOW, 400).await;
        activate(page, "#to-here").await;
        at_part_three(page, &WINDOW).await;
        step(page, "back", "Long").await;
        back_at(page, &WINDOW, 400).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn forward_to_a_section_of_the_page_returns_to_the_section() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        reduce_motion(page).await;
        scroll(page, &WINDOW, 400).await;
        activate(page, "#to-here").await;
        at_part_three(page, &WINDOW).await;
        step(page, "back", "Long").await;
        back_at(page, &WINDOW, 400).await;
        step(page, "forward", "Long").await;
        at_part_three(page, &WINDOW).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fragment_that_names_nothing_opens_the_page_at_the_top() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        watch_frames(page, &WINDOW).await;
        follow(page, "#to-nowhere", "Long").await;
        every_frame_at(page, "Long", 0).await;
        let hash: String = page.eval("location.hash").await.expect("the address");
        assert_eq!(hash, "#nowhere");
        let console = page.console();
        assert!(
            console.iter().any(|line| line.level == "info"
                && line.text.contains("fragment #nowhere names no element")),
            "the navigator says the fragment names nothing: {console:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fragment_holding_markup_never_runs_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        follow(page, "#to-markup", "Long").await;
        let ran: bool = page
            .eval("window.__ran === true")
            .await
            .expect("the window is read");
        assert!(!ran, "the fragment's markup was never put into the page");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fragment_holding_a_selector_opens_the_page_at_the_top() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        watch_frames(page, &WINDOW).await;
        follow(page, "#to-selector", "Long").await;
        every_frame_at(page, "Long", 0).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pages_smooth_scrolling_carries_the_motion() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        watch_frames(page, &WINDOW).await;
        follow(page, "#to-there", "Long").await;
        at_part_three(page, &WINDOW).await;
        let reached = offset(page, &WINDOW).await;
        let offsets = frames_showing(page, "Long").await;
        assert!(
            offsets.iter().any(|top| *top > 0 && *top < reached),
            "the page moved smoothly to {reached}: {offsets:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn with_reduced_motion_the_section_is_reached_at_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        reduce_motion(page).await;
        watch_frames(page, &WINDOW).await;
        follow(page, "#to-there", "Long").await;
        at_part_three(page, &WINDOW).await;
        let reached = offset(page, &WINDOW).await;
        every_frame_at(page, "Long", reached).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_to_a_page_opened_at_a_section_returns_to_the_place_left() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/longer").await;
        reduce_motion(page).await;
        follow(page, "#to-there", "Long").await;
        at_part_three(page, &WINDOW).await;
        let section = offset(page, &WINDOW).await;
        let left = scroll_to_the_end(page).await;
        assert_ne!(left, section, "the page is scrolled away from the section");
        follow(page, "#onward", "Longer").await;
        watch_frames(page, &WINDOW).await;
        step(page, "back", "Long").await;
        every_frame_at(page, "Long", left).await;
        assert_no_console_error(page);
    })
    .await;
}
