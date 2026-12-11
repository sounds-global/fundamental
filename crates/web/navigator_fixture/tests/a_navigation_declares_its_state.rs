//! A page can tell that a navigation is under way and how it ended: `data-navigation` on `<html>`
//! reads `pending` from the start of a navigation until its answer is applied or handed to a full
//! page load, and `idle` otherwise; the document gets a `fundamental:navigation` event at each
//! end. The page on screen stays usable while it is `pending`.
//!
//! `/slow` answers only once a test lets it go, so a test reads the state while that answer is
//! held, and then lets it go.

use fundamental_navigator_fixture::{
    Fixture, Islands, LET_GO, UNTIL_SHOWN, assert_no_console_error, follow, in_the_browser,
    in_the_browser_with, open, path, shows,
};
use fundamental_test_browser::Page;

/// The link to the page whose answer is held back.
const SLOW: &str = "nav a[href='/slow']";

/// The page's own counter, in the content beside the shell.
const PAGE_COUNTER: &str = "main button";

/// Writes each event to the tab's storage as one word, so a full page load keeps what it said.
const RECORD: &str = "sessionStorage.setItem('seen', '[]'); \
     document.addEventListener('fundamental:navigation', (event) => { \
        const { state, destination, cause, outcome } = event.detail; \
        const seen = JSON.parse(sessionStorage.getItem('seen')); \
        seen.push([state, new URL(destination).pathname, cause, outcome ?? ''].join(':')); \
        sessionStorage.setItem('seen', JSON.stringify(seen)); \
     }); true";

/// Starts recording the navigation events of the page.
async fn record(page: &Page) {
    let _: bool = page.eval(RECORD).await.expect("the events are recorded");
}

/// What the page said so far, as `state:path:cause:outcome` for each event, in order.
async fn seen(page: &Page) -> Vec<String> {
    let json: String = page
        .eval("sessionStorage.getItem('seen')")
        .await
        .expect("the events are read");
    serde_json::from_str(&json).expect("the events are a list")
}

/// What `data-navigation` reads.
async fn state(page: &Page) -> String {
    page.eval("document.documentElement.getAttribute('data-navigation') ?? ''")
        .await
        .expect("the state is read")
}

/// Waits until `data-navigation` reads `wanted`.
async fn until_state(page: &Page, wanted: &str) {
    page.wait_for(
        &format!("document.documentElement.getAttribute('data-navigation') === '{wanted}'"),
        UNTIL_SHOWN,
    )
    .await
    .unwrap_or_else(|error| panic!("the state never read {wanted}: {error}"));
}

/// Lets the held answers of `/slow` go.
async fn let_go(fixture: &Fixture) {
    reqwest::get(fixture.url(LET_GO))
        .await
        .and_then(reqwest::Response::error_for_status)
        .expect("the held answers are let go");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_pending_until_its_answer_is_applied() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        assert_eq!(state(page).await, "idle");
        record(page).await;
        page.click(SLOW).await.expect("the slow link is clicked");
        until_state(page, "pending").await;
        assert_eq!(seen(page).await, ["pending:/slow:link:"]);
        let_go(fixture).await;
        shows(page, "Slow").await;
        until_state(page, "idle").await;
        assert_eq!(
            seen(page).await,
            ["pending:/slow:link:", "idle:/slow:link:swap"]
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_is_a_navigation_caused_by_the_history() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        record(page).await;
        let _: bool = page
            .eval("(() => { history.back(); return true; })()")
            .await
            .expect("the history steps back");
        shows(page, "Home").await;
        until_state(page, "idle").await;
        assert_eq!(
            seen(page).await,
            ["pending:/:history:", "idle:/:history:swap"]
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_superseded_navigation_ends_and_the_newer_one_keeps_the_state_pending() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        record(page).await;
        page.click(SLOW).await.expect("the slow link is clicked");
        until_state(page, "pending").await;
        page.click("nav a[href='/second']")
            .await
            .expect("the second link is clicked");
        shows(page, "Second").await;
        until_state(page, "idle").await;
        let_go(fixture).await;
        assert_eq!(
            seen(page).await,
            [
                "pending:/slow:link:",
                "pending:/slow:link:superseded",
                "pending:/second:link:",
                "idle:/second:link:swap",
            ]
        );
        assert_eq!(path(page).await, "/second");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_handed_to_a_full_page_load_ends_the_navigation_as_a_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        record(page).await;
        page.click("#plain")
            .await
            .expect("the link to the plain answer is clicked");
        page.wait_for(
            "location.pathname === '/plain' && document.readyState === 'complete'",
            UNTIL_SHOWN,
        )
        .await
        .expect("the page is loaded whole");
        assert_eq!(
            seen(page).await,
            ["pending:/plain:link:", "idle:/plain:link:load"]
        );
        assert_ne!(state(page).await, "pending");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_on_screen_still_works_while_a_navigation_is_pending() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        page.click(SLOW).await.expect("the slow link is clicked");
        until_state(page, "pending").await;
        page.click(PAGE_COUNTER)
            .await
            .expect("the counter is clicked");
        page.wait_for(
            &format!("document.querySelector('{PAGE_COUNTER}').textContent === 'Page clicks: 1'"),
            UNTIL_SHOWN,
        )
        .await
        .expect("the counter counts the click while the navigation is pending");
        assert_eq!(state(page).await, "pending");
        let_go(fixture).await;
        shows(page, "Slow").await;
        until_state(page, "idle").await;
        assert_no_console_error(page);
    })
    .await;
}
