//! A newer navigation supersedes an older one: the older request is aborted and its answer is
//! never applied, however late it arrives. A person who clicks two links quickly ends on the
//! last one, and Back pressed while a page is still loading ends on the page before.
//!
//! `/slow` answers only once a test lets it go, so every test here clicks its link, acts while
//! that answer is held, and then lets it go.

use std::time::Duration;

use fundamental::web::NAVIGATE_HEADER;
use fundamental_navigator_fixture::{
    Fixture, LET_GO, assert_no_console_error, in_the_browser, open,
};
use fundamental_test_browser::{Page, ResourceType, SeenRequest};
use serde_json::to_string;

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// The link to the page whose answer is held back.
const SLOW: &str = "nav a[href='/slow']";

/// How the browser words a request the page itself cancelled.
const ABORTED: &str = "net::ERR_ABORTED";

/// `text` as a script's string literal.
fn literal(text: &str) -> String {
    to_string(text).expect("a string as JSON")
}

/// Waits until the page's heading reads `heading`.
async fn shows(page: &Page, heading: &str) {
    page.wait_for(
        &format!(
            "document.querySelector('h1')?.textContent === {}",
            literal(heading)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page is shown");
}

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    shows(page, heading).await;
}

/// Clicks the link to `/slow`, whose answer stays on its way until [`let_go`].
async fn click_slow(page: &Page) {
    page.click(SLOW).await.expect("the slow link is clicked");
}

/// Lets the held answers of `/slow` go, then waits until the page itself has been answered for
/// `/slow`: by then an answer held for the page earlier would have arrived too.
async fn let_go(page: &Page, fixture: &Fixture) {
    reqwest::get(fixture.url(LET_GO))
        .await
        .and_then(reqwest::Response::error_for_status)
        .expect("the held answers are let go");
    let arrived: bool = page
        .eval(&format!(
            "fetch('/slow', {{ headers: {{ {}: '1' }} }}).then((answer) => answer.text()) \
             .then((text) => text.includes('arrival'))",
            literal(NAVIGATE_HEADER)
        ))
        .await
        .expect("the page asks for /slow itself");
    assert!(arrived, "the answer of /slow goes once it is let go");
}

/// The page's address, without its origin.
async fn path(page: &Page) -> String {
    page.eval("location.pathname + location.search")
        .await
        .expect("the address")
}

/// The browser tab's title.
async fn title(page: &Page) -> String {
    page.eval("document.title").await.expect("the title")
}

/// How many entries the tab's history holds.
async fn entries(page: &Page) -> u32 {
    page.eval("history.length").await.expect("the history")
}

/// The navigation requests the navigator made for `/slow`, in the order they were sent.
fn slow_navigations(page: &Page) -> Vec<SeenRequest> {
    page.requests()
        .into_iter()
        .filter(|request| {
            request.url.ends_with("/slow")
                && request.resource == ResourceType::Fetch
                && request.header(NAVIGATE_HEADER).is_some()
        })
        .collect()
}

/// Asserts that no document was loaded after the page was opened.
fn no_document_after_open(page: &Page) {
    let documents = page
        .requests()
        .into_iter()
        .filter(|request| request.resource == ResourceType::Document)
        .count();
    assert_eq!(documents, 1, "{:?}", page.requests());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_later_click_wins_over_a_slow_one() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        click_slow(page).await;
        follow(page, "nav a[href='/second']", "Second").await;
        let_go(page, fixture).await;
        shows(page, "Second").await;
        assert_eq!(path(page).await, "/second");
        assert_eq!(title(page).await, "Second");
        let absent: bool = page
            .eval("document.querySelector('.arrival') === null")
            .await
            .expect("the content is read");
        assert!(absent, "the slow page's content is never shown");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_older_request_is_aborted() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        click_slow(page).await;
        follow(page, "nav a[href='/second']", "Second").await;
        let_go(page, fixture).await;
        let slow = slow_navigations(page);
        let first = slow.first().expect("the slow page was asked for");
        assert_eq!(first.failure.as_deref(), Some(ABORTED), "{slow:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_later_page_adds_a_history_entry() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = entries(page).await;
        click_slow(page).await;
        follow(page, "nav a[href='/second']", "Second").await;
        let_go(page, fixture).await;
        assert_eq!(entries(page).await, before + 1);
        let _: bool = page
            .eval("(() => { history.back(); return true; })()")
            .await
            .expect("the history steps back");
        shows(page, "Home").await;
        assert_eq!(path(page).await, "/");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_while_a_page_loads_ends_on_the_page_before() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let before = entries(page).await;
        click_slow(page).await;
        let _: bool = page
            .eval("(() => { history.back(); return true; })()")
            .await
            .expect("the history steps back");
        shows(page, "Home").await;
        let_go(page, fixture).await;
        shows(page, "Home").await;
        assert_eq!(path(page).await, "/");
        assert_eq!(title(page).await, "Home");
        assert_eq!(entries(page).await, before);
        let slow = slow_navigations(page);
        let first = slow.first().expect("the slow page was asked for");
        assert_eq!(first.failure.as_deref(), Some(ABORTED), "{slow:?}");
        no_document_after_open(page);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_slow_link_clicked_twice_is_applied_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = entries(page).await;
        click_slow(page).await;
        click_slow(page).await;
        let_go(page, fixture).await;
        shows(page, "Slow").await;
        page.wait_for("document.querySelector('.arrival') !== null", UNTIL_SHOWN)
            .await
            .expect("the slow page's content is shown");
        assert_eq!(path(page).await, "/slow");
        assert_eq!(title(page).await, "Slow");
        assert_eq!(entries(page).await, before + 1);
        let headings: u32 = page
            .eval("document.querySelectorAll('h1').length")
            .await
            .expect("the headings are counted");
        assert_eq!(headings, 1);
        let slow = slow_navigations(page);
        let first = slow.first().expect("the slow page was asked for");
        assert_eq!(first.failure.as_deref(), Some(ABORTED), "{slow:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_aborted_request_is_no_failure() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let _: bool = page
            .eval("(() => { window.__stayed = true; return true; })()")
            .await
            .expect("the window is marked");
        click_slow(page).await;
        follow(page, "nav a[href='/second']", "Second").await;
        let_go(page, fixture).await;
        let stayed: bool = page
            .eval("window.__stayed === true")
            .await
            .expect("the window is read");
        assert!(stayed, "the page was not loaded whole");
        no_document_after_open(page);
        assert_no_console_error(page);
    })
    .await;
}
