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
    open(page, fixture, "/links").await;
    mark_the_window(page).await;
    let before = page.requests().len();
    follow(page, selector, heading).await;
    assert!(!the_window_stayed(page).await, "the page was loaded whole");
    let requests = since(page, before);
    assert!(
        requests
            .iter()
            .any(|request| loads_the_document(request, path)),
        "{requests:?}"
    );
}

/// Opens `/links`, clicks the link `selector` and waits until the document at the address that
/// ends with `path`, which has no heading, is shown by a full page load.
async fn a_full_load_of_a_document_after(
    page: &Page,
    fixture: &Fixture,
    selector: &str,
    path: &str,
) {
    open(page, fixture, "/links").await;
    mark_the_window(page).await;
    let before = page.requests().len();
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
    assert!(!the_window_stayed(page).await, "the page was loaded whole");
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
        a_full_load_after(page, fixture, "#guarded", "/guarded", "Sign in first").await;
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

#[tokio::test(flavor = "multi_thread")]
async fn in_development_each_full_load_writes_one_line_that_names_its_reason() {
    in_development(async |page: &Page, fixture: &Fixture| {
        for (selector, path, reason) in [
            (
                "#plain",
                "/plain",
                "carries no Fundamental-Navigation header",
            ),
            ("#not-html", "/not-html", "is not HTML"),
            ("#guarded", "/guarded", "is a 401"),
            ("#failing", "/failing", "is a server error"),
            ("#away", "/second", "could not be fetched"),
        ] {
            let before = the_navigators_lines(page).len();
            a_full_load_of_a_document_after(page, fixture, selector, path).await;
            let lines: Vec<ConsoleLine> = the_navigators_lines(page)
                .into_iter()
                .skip(before)
                .collect();
            assert_eq!(lines.len(), 1, "{selector}: {lines:?}");
            assert!(lines[0].text.contains(reason), "{selector}: {lines:?}");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_a_full_load_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_after(page, fixture, "#plain", "/plain", "Plain").await;
        let lines = the_navigators_lines(page);
        assert!(lines.is_empty(), "{lines:?}");
    })
    .await;
}
