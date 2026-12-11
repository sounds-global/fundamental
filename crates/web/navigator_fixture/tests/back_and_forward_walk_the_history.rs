//! Back and Forward walk through the pages a person navigated to: the navigator shows the
//! entry's page without a document request and without adding an entry, and gives each entry
//! an opaque key in its state.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, assert_no_console_error, in_the_browser, open};
use fundamental_test_browser::{Page, ResourceType, SeenRequest};
use serde_json::{Map, Value, json, to_string};

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// An opaque key, as a script's pattern: random hex, which names no address and holds no
/// content.
const OPAQUE: &str = "/^[0-9a-f]{32}$/";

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

/// Takes the history one `step` (`back` or `forward`), as the browser's button does, and waits
/// until the page's heading reads `heading`.
async fn step(page: &Page, step: &str, heading: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ history.{step}(); return true; }})()"))
        .await
        .expect("the history steps");
    shows(page, heading).await;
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

/// The requests the page made after its first `before`.
fn since(page: &Page, before: usize) -> Vec<SeenRequest> {
    page.requests().into_iter().skip(before).collect()
}

/// Asserts that none of `requests` loaded a document.
fn no_document(requests: &[SeenRequest]) {
    assert!(
        !requests
            .iter()
            .any(|request| request.resource == ResourceType::Document),
        "{requests:?}"
    );
}

/// The state of the history entry on screen.
async fn state(page: &Page) -> Value {
    page.eval("history.state").await.expect("the entry's state")
}

/// How many values the entry's state holds, when it is an object.
async fn held(page: &Page) -> Option<usize> {
    state(page).await.as_object().map(Map::len)
}

/// The opaque key in the entry's state: its one value that looks like one, when it has it.
async fn key_of(page: &Page) -> Option<String> {
    page.eval(&format!(
        "(() => {{ const state = history.state; \
           if (!state || typeof state !== 'object') return null; \
           const keys = Object.values(state).filter((value) => \
             typeof value === 'string' && {OPAQUE}.test(value)); \
           return keys.length === 1 ? keys[0] : null; }})()"
    ))
    .await
    .expect("the entry's key")
}

#[tokio::test(flavor = "multi_thread")]
async fn back_shows_the_page_before_without_a_document_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let before = page.requests().len();
        step(page, "back", "Home").await;
        no_document(&since(page, before));
        assert_eq!(path(page).await, "/");
        assert_eq!(title(page).await, "Home");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn forward_shows_the_page_again_without_a_document_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        step(page, "back", "Home").await;
        let before = page.requests().len();
        step(page, "forward", "Second").await;
        no_document(&since(page, before));
        assert_eq!(path(page).await, "/second");
        assert_eq!(title(page).await, "Second");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_and_forward_add_no_history_entry() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let entries: u32 = page.eval("history.length").await.expect("the history");
        step(page, "back", "Home").await;
        step(page, "forward", "Second").await;
        let after: u32 = page.eval("history.length").await.expect("the history");
        assert_eq!(after, entries);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_entry_holds_an_opaque_key_and_nothing_else() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let first = key_of(page).await.expect("the loaded entry has a key");
        assert_eq!(held(page).await, Some(1), "{}", state(page).await);
        follow(page, "nav a[href='/second']", "Second").await;
        let second = key_of(page).await.expect("the new entry has a key");
        assert_eq!(held(page).await, Some(1), "{}", state(page).await);
        assert_ne!(first, second);
        step(page, "back", "Home").await;
        assert_eq!(key_of(page).await, Some(first));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_from_a_full_load_comes_back_the_same_way() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        let loaded = key_of(page).await.expect("the loaded entry is given a key");
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        let before = page.requests().len();
        step(page, "back", "Ada Lovelace").await;
        no_document(&since(page, before));
        assert_eq!(path(page).await, "/people/ada");
        assert_eq!(key_of(page).await, Some(loaded));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_a_page_pushed_is_shown_by_its_address_with_its_state_kept() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/filtered").await;
        let _: bool = page
            .eval(
                "(() => { history.pushState({ panel: 'open' }, '', '/filtered?panel=open'); \
                 return true; })()",
            )
            .await
            .expect("the page pushes an entry of its own");
        follow(page, "nav a[href='/second']", "Second").await;
        let before = page.requests().len();
        step(page, "back", "Filtered").await;
        page.wait_for(
            "document.querySelector('.query')?.textContent === 'panel=open'",
            UNTIL_SHOWN,
        )
        .await
        .expect("the content is the entry's address's");
        no_document(&since(page, before));
        assert_eq!(path(page).await, "/filtered?panel=open");
        let kept = state(page).await;
        assert_eq!(kept["panel"], json!("open"), "{kept}");
        assert_eq!(held(page).await, Some(2), "{kept}");
        assert!(
            key_of(page).await.is_some(),
            "the entry is given a key: {kept}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_state_that_is_not_a_plain_object_is_kept_without_a_key() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let _: bool = page
            .eval("(() => { history.replaceState('mine', ''); return true; })()")
            .await
            .expect("the page replaces the entry's state");
        step(page, "back", "Home").await;
        let before = page.requests().len();
        step(page, "forward", "Second").await;
        no_document(&since(page, before));
        assert_eq!(state(page).await, json!("mine"));
        assert_eq!(key_of(page).await, None);
        let console = page.console();
        assert!(
            console
                .iter()
                .any(|line| line.level == "warning" && line.text.contains("not a plain object")),
            "{console:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_that_is_no_navigation_render_is_reloaded_in_place() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let _: bool = page
            .eval(
                "(() => { history.pushState({ mark: 'kept' }, '', '/plain'); \
                 history.pushState(null, '', '/links'); window.__stayed = true; \
                 return true; })()",
            )
            .await
            .expect("the page pushes two entries of its own");
        let entries: u32 = page.eval("history.length").await.expect("the history");
        let before = page.requests().len();
        step(page, "back", "Plain").await;
        let stayed: bool = page
            .eval("window.__stayed === true")
            .await
            .expect("the window is read");
        assert!(!stayed, "the page was loaded whole");
        let requests = since(page, before);
        assert!(
            requests
                .iter()
                .any(|request| request.resource == ResourceType::Document),
            "{requests:?}"
        );
        assert_eq!(path(page).await, "/plain");
        let after: u32 = page.eval("history.length").await.expect("the history");
        assert_eq!(after, entries, "the entry was reloaded, not added");
        let kept = state(page).await;
        assert_eq!(
            kept["mark"],
            json!("kept"),
            "the entry keeps its state: {kept}"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_reload_back_shows_the_page_navigated_to_earlier() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        follow(page, "nav a[href='/links']", "Links").await;
        page.next_load(async |page: &Page| page.call("Page.reload", json!({})).await.map(drop))
            .await
            .expect("the page reloads");
        shows(page, "Links").await;
        step(page, "back", "Second").await;
        assert_eq!(path(page).await, "/second");
        assert_eq!(title(page).await, "Second");
    })
    .await;
}
