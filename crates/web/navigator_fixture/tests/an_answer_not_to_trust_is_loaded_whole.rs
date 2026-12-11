//! When the answer to a navigation is not one the navigator can trust, the person gets a full
//! page load of the address they asked for, never half an app. A page that does not exist is the
//! one answer that stays inside the shell.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, READER, SESSION_COOKIE, UNTIL_SHOWN, assert_no_console_error, follow, in_development,
    in_the_browser, literal, open, shows,
};
use fundamental_test_browser::{ConsoleLine, Page, ResourceType, SeenRequest};
use serde_json::json;

/// How often a test looks again at the requests the page made.
const POLL: Duration = Duration::from_millis(50);

/// Puts a mark on the window, which a full page load does not carry over.
async fn mark_the_window(page: &Page) {
    let _: bool = page
        .eval("(() => { window.__stayed = true; return true; })()")
        .await
        .expect("the window is marked");
}

/// Whether the window is the one [`mark_the_window`] marked.
async fn the_window_stayed(page: &Page) -> bool {
    page.eval("window.__stayed === true")
        .await
        .expect("the window is read")
}

/// Puts a mark on the first element `selector` matches: a property of the node itself, which no
/// other node built from the same HTML carries.
async fn mark(page: &Page, selector: &str) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ document.querySelector({}).__mark = 'kept'; return true; }})()",
            literal(selector)
        ))
        .await
        .expect("the node is marked");
}

/// Whether the first element `selector` matches is the node [`mark`] marked.
async fn marked(page: &Page, selector: &str) -> bool {
    page.eval(&format!(
        "document.querySelector({})?.__mark === 'kept'",
        literal(selector)
    ))
    .await
    .expect("the node is read")
}

/// The requests the page made after its first `before`.
fn since(page: &Page, before: usize) -> Vec<SeenRequest> {
    page.requests().into_iter().skip(before).collect()
}

/// Whether `request` is a document request for an address that ends with `path`.
fn loads_the_document(request: &SeenRequest, path: &str) -> bool {
    request.resource == ResourceType::Document && request.url.ends_with(path)
}

/// Waits until the page has made, after its first `before`, a document request for an address
/// that ends with `path`.
///
/// # Panics
/// When no such request is made within [`UNTIL_SHOWN`].
async fn until_a_document_request(page: &Page, before: usize, path: &str) {
    let deadline = tokio::time::Instant::now() + UNTIL_SHOWN;
    while !since(page, before)
        .iter()
        .any(|request| loads_the_document(request, path))
    {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no document request for {path}: {:?}",
            since(page, before)
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Opens `/links` and marks its window, lets `arrive` click a link and wait for the new page,
/// given how many requests the page had made before the click, and checks that the new page
/// came in a new window: it was loaded whole.
async fn loaded_whole_after(page: &Page, fixture: &Fixture, arrive: impl AsyncFnOnce(usize)) {
    open(page, fixture, "/links").await;
    mark_the_window(page).await;
    let before = page.requests().len();
    arrive(before).await;
    assert!(!the_window_stayed(page).await, "the page was loaded whole");
}

/// Opens `/links`, clicks the link `selector` and checks that the page whose heading is
/// `heading` arrived by a full page load of the address that ends with `path`: a document
/// request for it, and a new window.
async fn a_full_load_after(
    page: &Page,
    fixture: &Fixture,
    selector: &str,
    path: &str,
    heading: &str,
) {
    loaded_whole_after(page, fixture, async |before| {
        follow(page, selector, heading).await;
        let requests = since(page, before);
        assert!(
            requests
                .iter()
                .any(|request| loads_the_document(request, path)),
            "{requests:?}"
        );
    })
    .await;
}

/// Opens `/links`, clicks the link `selector` and waits until the document at the address that
/// ends with `path`, which has no heading, is shown by a full page load.
async fn a_full_load_of_a_document_after(
    page: &Page,
    fixture: &Fixture,
    selector: &str,
    path: &str,
) {
    loaded_whole_after(page, fixture, async |before| {
        page.click(selector).await.expect("the link is clicked");
        until_a_document_request(page, before, path).await;
        page.wait_for(
            &format!(
                "location.pathname === {} && document.readyState === 'complete'",
                literal(path)
            ),
            UNTIL_SHOWN,
        )
        .await
        .expect("the document is shown");
    })
    .await;
}

/// The keys of the slots the page on screen carries, outermost first.
async fn slot_keys(page: &Page) -> Vec<String> {
    page.eval(
        "(() => { \
            const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT); \
            const keys = []; \
            for (let node = walker.nextNode(); node; node = walker.nextNode()) { \
                if (node.data.startsWith('slot:')) keys.push(node.data.slice(5)); \
            } \
            return keys; \
        })()",
    )
    .await
    .expect("the page's slots")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_fails_is_handed_to_a_document_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let _: serde_json::Value = page
            .call(
                "Network.emulateNetworkConditions",
                json!({
                    "offline": true,
                    "latency": 0,
                    "downloadThroughput": -1,
                    "uploadThroughput": -1,
                }),
            )
            .await
            .expect("the browser goes offline");
        let before = page.requests().len();
        page.click("#same-app").await.expect("the link is clicked");
        until_a_document_request(page, before, "/second?from=links").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guarded_page_answered_401_ends_in_a_full_load_of_the_gate() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let root_layout = slot_keys(page).await[0].clone();
        a_full_load_after(page, fixture, "#guarded", "/guarded", "Sign in first").await;
        assert_eq!(
            slot_keys(page).await,
            [root_layout],
            "the gate wears the root layout only"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_session_ended_a_guarded_link_shows_the_gate_and_never_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let _: bool = page
            .eval(&format!(
                "(() => {{ document.cookie = {}; return true; }})()",
                literal(&format!("{SESSION_COOKIE}={READER}; path=/"))
            ))
            .await
            .expect("the session starts");
        open(page, fixture, "/guarded").await;
        shows(page, "Guarded").await;
        let _: bool = page
            .eval(&format!(
                "(() => {{ document.cookie = {}; return true; }})()",
                literal(&format!("{SESSION_COOKIE}=; path=/; max-age=0"))
            ))
            .await
            .expect("the session ends");
        mark_the_window(page).await;
        follow(page, "#more", "Sign in first").await;
        assert!(!the_window_stayed(page).await, "the gate was loaded whole");
        let text: String = page
            .eval("document.body.textContent")
            .await
            .expect("the page's text");
        assert!(!text.contains("More guarded"), "{text}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_error_ends_in_a_full_load_of_the_error_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_after(
            page,
            fixture,
            "#failing",
            "/failing",
            "Something went wrong",
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_served_file_that_is_no_page_ends_in_a_full_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_of_a_document_after(page, fixture, "#file", "/files/notes.txt").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_is_not_html_ends_in_a_full_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_of_a_document_after(page, fixture, "#not-html", "/not-html").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_within_the_app_is_followed_to_its_final_address() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        mark_the_window(page).await;
        let before = page.requests().len();
        follow(page, "#moved", "Second").await;
        assert!(the_window_stayed(page).await, "the content was swapped");
        let address: String = page
            .eval("location.pathname + location.search")
            .await
            .expect("the address");
        assert_eq!(address, "/second?from=moved");
        let requests = since(page, before);
        assert!(
            !requests
                .iter()
                .any(|request| request.resource == ResourceType::Document),
            "{requests:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_to_another_origin_ends_in_a_full_load_of_the_address_clicked() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        mark_the_window(page).await;
        let before = page.requests().len();
        page.click("#away").await.expect("the link is clicked");
        until_a_document_request(page, before, "/away").await;
        shows(page, "Second").await;
        assert!(!the_window_stayed(page).await, "the page was loaded whole");
        let host: String = page.eval("location.hostname").await.expect("the address");
        assert_eq!(
            host, "localhost",
            "the browser followed the redirect itself"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_does_not_exist_shows_the_not_found_page_inside_the_shell() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        mark_the_window(page).await;
        mark(page, "nav").await;
        follow(page, "#missing", "Not found").await;
        assert!(the_window_stayed(page).await, "the content was swapped");
        assert!(marked(page, "nav").await, "the sidebar is the same node");
        let path: String = page.eval("location.pathname").await.expect("the address");
        assert_eq!(path, "/nowhere");
    })
    .await;
}

/// The lines the navigator wrote to the console.
fn the_navigators_lines(page: &Page) -> Vec<ConsoleLine> {
    page.console()
        .into_iter()
        .filter(|line| line.text.contains("fundamental:"))
        .collect()
}

/// Follows the link `selector` from `/links` to a full page load of the document at `path`, and
/// checks that the navigator wrote one line for it, which names `reason`.
async fn writes_one_line_naming(
    page: &Page,
    fixture: &Fixture,
    selector: &str,
    path: &str,
    reason: &str,
) {
    a_full_load_of_a_document_after(page, fixture, selector, path).await;
    let lines = the_navigators_lines(page);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].text.contains(reason), "{lines:?}");
}

/// Follows the link `selector` from `/links` to a full page load of the document at `path`, and
/// checks that the navigator wrote no line for it.
async fn writes_no_line(page: &Page, fixture: &Fixture, selector: &str, path: &str) {
    a_full_load_of_a_document_after(page, fixture, selector, path).await;
    let lines = the_navigators_lines(page);
    assert!(lines.is_empty(), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_an_answer_with_no_navigation_header_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(
            page,
            fixture,
            "#plain",
            "/plain",
            "carries no Fundamental-Navigation header",
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_an_answer_that_is_not_html_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(page, fixture, "#not-html", "/not-html", "is not HTML").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_a_401_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(page, fixture, "#guarded", "/guarded", "is a 401").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_a_server_error_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(page, fixture, "#failing", "/failing", "is a server error").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_a_redirect_to_another_origin_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(page, fixture, "#away", "/second", "could not be fetched").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_an_answer_with_no_navigation_header_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        writes_no_line(page, fixture, "#plain", "/plain").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_an_answer_that_is_not_html_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        writes_no_line(page, fixture, "#not-html", "/not-html").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_a_401_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        writes_no_line(page, fixture, "#guarded", "/guarded").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_a_server_error_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        writes_no_line(page, fixture, "#failing", "/failing").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_a_request_that_fails_still_writes_one_line_naming_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        writes_one_line_naming(page, fixture, "#away", "/second", "could not be fetched").await;
    })
    .await;
}
