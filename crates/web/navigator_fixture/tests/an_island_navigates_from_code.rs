//! An island navigates from code with one call: the navigator shows the page as it shows a
//! link's, with the real island bundle. An address of another origin, and one that is no page
//! address, never reach the navigator's fetch.

use fundamental::web::NAVIGATE_HEADER;
use fundamental_navigator_fixture::{
    Fixture, Islands, UNTIL_SHOWN, assert_no_console_error, assert_no_document_since, follow,
    in_the_browser_with, mark_the_window, open, path, requests_since, the_window_stayed,
};
use fundamental_test_browser::{ConsoleLine, Page, ResourceType};
use serde_json::json;
use std::time::Duration;
use tokio::time::sleep;

/// What the page's `fundamental:navigation` events said, as `state:path:cause:outcome`, from the
/// moment [`record`] ran.
const SEEN: &str = "window.__seen";

/// Starts recording the navigation events of the page.
async fn record(page: &Page) {
    let _: bool = page
        .eval(
            "window.__seen = []; \
             document.addEventListener('fundamental:navigation', (event) => { \
                const { state, destination, cause, outcome } = event.detail; \
                window.__seen.push([state, new URL(destination).pathname, cause, outcome ?? ''].join(':')); \
             }); true",
        )
        .await
        .expect("the events are recorded");
}

/// Whether the console reported the refusal of a `javascript:` address.
fn refused(page: &Page) -> bool {
    page.console().iter().any(is_the_refusal)
}

/// Waits, for a bounded time, until the console reports the refusal.
async fn until_refused(page: &Page) {
    for _ in 0..50 {
        if refused(page) {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
}

/// Whether `line` is the refusal of a `javascript:` address.
fn is_the_refusal(line: &ConsoleLine) -> bool {
    line.level == "error" && line.text.contains("navigate refused the javascript:")
}

/// The number of entries the history holds.
async fn entries(page: &Page) -> u32 {
    page.eval("history.length").await.expect("the history")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pushed_address_is_shown_without_a_document_request_and_adds_an_entry() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/commands").await;
        let before = page.requests().len();
        let held = entries(page).await;
        follow(page, "#push", "Second").await;
        assert_eq!(path(page).await, "/second?from=code");
        assert_no_document_since(page, before);
        let fetched = requests_since(page, before)
            .into_iter()
            .filter(|request| request.header(NAVIGATE_HEADER).is_some())
            .count();
        assert_eq!(fetched, 1);
        assert_eq!(entries(page).await, held + 1);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_address_is_shown_and_the_history_keeps_its_length() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/commands").await;
        let before = page.requests().len();
        let held = entries(page).await;
        follow(page, "#replace", "Second").await;
        assert_eq!(path(page).await, "/second?from=code");
        assert_no_document_since(page, before);
        assert_eq!(entries(page).await, held);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_events_name_the_cause_code() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/commands").await;
        record(page).await;
        follow(page, "#push", "Second").await;
        page.wait_for(&format!("{SEEN}.length === 2"), UNTIL_SHOWN)
            .await
            .expect("both events arrive");
        let seen: Vec<String> = page.eval(SEEN).await.expect("the events are read");
        assert_eq!(seen, ["pending:/second:code:", "idle:/second:code:swap"]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_on_another_origin_is_never_fetched_by_the_navigator() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/commands").await;
        let origin: String = page.eval("location.origin").await.expect("the origin");
        let before = page.requests().len();
        page.click("#elsewhere")
            .await
            .expect("the button is clicked");
        page.wait_for(
            &format!("!location.href.startsWith('{origin}')"),
            UNTIL_SHOWN,
        )
        .await
        .expect("the browser leaves the fixture");
        let requests = requests_since(page, before);
        assert!(
            requests
                .iter()
                .all(|request| request.header(NAVIGATE_HEADER).is_none()),
            "{requests:?}"
        );
        assert!(
            requests.iter().any(|request| {
                request.resource == ResourceType::Document
                    && request.url.contains("foreign.invalid")
            }),
            "the browser was handed the address: {requests:?}"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_address_is_refused_in_the_console_and_nothing_runs() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/commands").await;
        let before = page.requests().len();
        page.click("#script").await.expect("the button is clicked");
        until_refused(page).await;
        assert!(refused(page), "{:?}", page.console());
        let ran: bool = page.eval("window.__ran === true").await.expect("read");
        assert!(!ran, "no script ran");
        assert_eq!(path(page).await, "/commands");
        assert_no_document_since(page, before);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_navigator_the_call_ends_in_a_full_page_load() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        page.call(
            "Network.setBlockedURLs",
            json!({ "urls": ["*/_fundamental/navigator.js*"] }),
        )
        .await
        .expect("the navigator's script is blocked");
        open(page, fixture, "/commands").await;
        mark_the_window(page).await;
        let before = page.requests().len();
        follow(page, "#push", "Second").await;
        assert_eq!(path(page).await, "/second?from=code");
        assert!(!the_window_stayed(page).await, "the page was loaded whole");
        assert!(
            requests_since(page, before)
                .iter()
                .any(|request| request.resource == ResourceType::Document),
        );
    })
    .await;
}
