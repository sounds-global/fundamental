//! What makes a navigation in place feel immediate: the page of a link the reader is about
//! to follow is fetched ahead, a page that takes a while says it is on its way, and a swap is
//! made in a view transition unless the reader asked for less motion.
//!
//! Served with the real island bundle, which carries the navigator.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser_with, open,
};
use fundamental_test_browser::Page;
use serde_json::json;
use tokio::time::sleep;

/// How long the page has to show what a step leads to.
const SOON: Duration = Duration::from_secs(10);

/// Longer than a pointer has to rest on a link before its page is fetched.
const A_REST: Duration = Duration::from_millis(400);

/// True while no navigation is under way.
const IDLE: &str = "document.documentElement.dataset.navigation === 'idle'";

/// The link to the second page.
const SECOND: &str = "document.querySelector(\"nav a[href='/second']\")";

/// How opaque the progress cue is, as its computed style says.
const CUE: &str = "getComputedStyle(document.getElementById('fundamental-progress')).opacity";

/// True once the page whose heading is `heading` is on screen and the navigation to it over.
fn shows(heading: &str) -> String {
    format!("document.querySelector('main h1')?.textContent === '{heading}' && {IDLE}")
}

/// Waits until `condition` holds, failing with what the console holds when it never does.
async fn until(page: &Page, condition: &str) {
    if let Err(error) = page.wait_for(condition, SOON).await {
        panic!(
            "`{condition}` never held: {error}; the console: {:?}",
            page.console()
        );
    }
}

/// Reads `expression` in the page.
async fn read<T: serde::de::DeserializeOwned>(page: &Page, expression: &str) -> T {
    page.eval(expression)
        .await
        .unwrap_or_else(|error| panic!("`{expression}` is not read: {error}"))
}

/// Runs `script` in the page.
async fn run(page: &Page, script: &str) {
    let ran: bool = read(page, &format!("({script}, true)")).await;
    assert!(ran);
}

/// Opens the first page and waits until it navigates in place.
async fn open_the_first_page(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/").await;
    until(page, IDLE).await;
}

/// How many times the page asked the fixture for the document at `path`.
fn asked_for(page: &Page, fixture: &Fixture, path: &str) -> usize {
    let url = fixture.url(path);
    page.requests()
        .iter()
        .filter(|request| request.url == url)
        .count()
}

/// Waits until the page has asked the fixture for the document at `path`.
async fn until_asked_for(page: &Page, fixture: &Fixture, path: &str) {
    let deadline = tokio::time::Instant::now() + SOON;
    while asked_for(page, fixture, path) == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{path} was never asked for; the console: {:?}",
            page.console()
        );
        sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_the_pointer_rests_on_is_fetched_before_its_click() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;

        run(
            page,
            &format!(
                "{SECOND}.dispatchEvent(new PointerEvent('pointerover', {{ bubbles: true }}))"
            ),
        )
        .await;
        until_asked_for(page, fixture, "/second").await;
        assert_eq!(
            read::<String>(page, "document.querySelector('main h1').textContent").await,
            "Home",
            "the page fetched ahead is not put on screen"
        );

        run(page, &format!("{SECOND}.click()")).await;
        until(page, &shows("Second")).await;

        assert_eq!(
            asked_for(page, fixture, "/second"),
            1,
            "the click fetched the page again"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pointer_that_only_crosses_a_link_fetches_nothing() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;

        run(
            page,
            &format!(
                "({SECOND}.dispatchEvent(new PointerEvent('pointerover', {{ bubbles: true }})), \
                 {SECOND}.dispatchEvent(new PointerEvent('pointerout', {{ bubbles: true }})))"
            ),
        )
        .await;
        sleep(A_REST).await;

        assert_eq!(asked_for(page, fixture, "/second"), 0);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_the_keyboard_or_a_finger_reaches_is_fetched_at_once() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;

        run(page, &format!("{SECOND}.focus()")).await;
        until_asked_for(page, fixture, "/second").await;

        run(
            page,
            "document.querySelector(\"nav a[href='/long']\")\
             .dispatchEvent(new Event('touchstart', { bubbles: true }))",
        )
        .await;
        until_asked_for(page, fixture, "/long").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_left_to_the_browser_is_not_fetched_ahead() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;

        run(
            page,
            "document.querySelector(\"nav a[data-navigation='reload']\").focus()",
        )
        .await;
        run(page, "document.querySelector(\"nav a[href='/']\").focus()").await;
        sleep(A_REST).await;

        assert_eq!(asked_for(page, fixture, "/second"), 0);
        assert_eq!(asked_for(page, fixture, "/"), 1, "the page on screen");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_takes_a_while_says_it_is_on_its_way_until_it_is_on_screen() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        assert_eq!(read::<String>(page, CUE).await, "0");

        run(
            page,
            "document.querySelector(\"nav a[href='/slow']\").click()",
        )
        .await;
        until(
            page,
            &format!("{CUE} === '1' && document.documentElement.dataset.navigation === 'busy'"),
        )
        .await;
        assert_eq!(
            read::<String>(page, "document.querySelector('main h1').textContent").await,
            "Home"
        );

        until(page, &shows("Slow")).await;
        until(page, &format!("{CUE} === '0'")).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_arrives_within_a_moment_shows_no_cue() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        run(
            page,
            "(window.__cued = false, new MutationObserver(() => { \
                if (document.getElementById('fundamental-progress').style.opacity === '1') \
                    window.__cued = true; \
             }).observe(document.getElementById('fundamental-progress'), { attributes: true }))",
        )
        .await;
        // Fetched ahead, so the click finds its page whatever the machine is busy with.
        run(page, &format!("{SECOND}.focus()")).await;
        until_asked_for(page, fixture, "/second").await;
        sleep(A_REST).await;

        run(page, &format!("{SECOND}.click()")).await;
        until(page, &shows("Second")).await;
        sleep(A_REST).await;

        assert!(!read::<bool>(page, "window.__cued").await, "the cue showed");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_swap_is_made_in_a_view_transition_unless_the_reader_asked_for_less_motion() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        run(
            page,
            "(window.__transitions = 0, window.__start = document.startViewTransition.bind(document), \
             document.startViewTransition = (update) => { \
                window.__transitions += 1; return window.__start(update); })",
        )
        .await;

        run(page, &format!("{SECOND}.click()")).await;
        until(page, &shows("Second")).await;
        assert_eq!(read::<u32>(page, "window.__transitions").await, 1);

        page.call(
            "Emulation.setEmulatedMedia",
            json!({ "features": [{ "name": "prefers-reduced-motion", "value": "reduce" }] }),
        )
        .await
        .expect("the reader asks for less motion");
        run(page, "document.querySelector(\"nav a[href='/']\").click()").await;
        until(page, &shows("Home")).await;
        assert_eq!(
            read::<u32>(page, "window.__transitions").await,
            1,
            "a swap was animated for a reader who asked for less motion"
        );
        assert_no_console_error(page);
    })
    .await;
}
