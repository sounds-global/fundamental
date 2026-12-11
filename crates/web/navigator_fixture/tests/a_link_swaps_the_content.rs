//! A click on a link to another page of the app changes only the content: the navigator fetches
//! the page's navigation render and swaps what lies below the deepest slot both pages share.

use std::time::Duration;

use fundamental::web::NAVIGATE_HEADER;
use fundamental_navigator_fixture::{Fixture, assert_no_console_error, in_the_browser, open};
use fundamental_test_browser::{Page, ResourceType, SeenRequest};

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// `text` as a script's string literal.
fn literal(text: &str) -> String {
    serde_json::to_string(text).expect("a string as JSON")
}

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    page.wait_for(
        &format!(
            "document.querySelector('h1')?.textContent === {}",
            literal(heading)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the new page is shown");
}

/// Puts a mark on the first element `selector` matches: a property of the node itself, which
/// no other node built from the same HTML carries.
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

/// Whether `request` asked for a navigation render.
fn navigates(request: &SeenRequest) -> bool {
    request.header(NAVIGATE_HEADER).is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_fetches_the_page_and_requests_no_document() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = page.requests().len();
        follow(page, "nav a[href='/second']", "Second").await;
        let requests = since(page, before);
        let fetched: Vec<&SeenRequest> = requests.iter().filter(|r| navigates(r)).collect();
        assert_eq!(fetched.len(), 1, "{requests:?}");
        assert_eq!(fetched[0].resource, ResourceType::Fetch, "{requests:?}");
        assert!(fetched[0].url.ends_with("/second"), "{requests:?}");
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
async fn the_shell_keeps_its_nodes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        mark(page, "nav").await;
        follow(page, "nav a[href='/second']", "Second").await;
        assert!(marked(page, "nav").await, "the sidebar is the same node");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_address_follows_the_new_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let path: String = page.eval("location.pathname").await.expect("the address");
        assert_eq!(path, "/second");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_navigation_adds_one_history_entry() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let entries: u32 = page.eval("history.length").await.expect("the history");
        follow(page, "nav a[href='/second']", "Second").await;
        let after: u32 = page.eval("history.length").await.expect("the history");
        assert_eq!(after, entries + 1);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_title_follows_the_new_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let title: String = page.eval("document.title").await.expect("the title");
        assert_eq!(title, "Second");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn under_a_nested_layout_only_the_detail_is_replaced() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        mark(page, ".list").await;
        mark(page, ".detail h1").await;
        follow(page, ".list a[href='/people/grace']", "Grace Hopper").await;
        assert!(marked(page, ".list").await, "the list is the same node");
        assert!(!marked(page, ".detail h1").await, "the detail is new");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn under_a_captured_segment_another_value_replaces_the_layout() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/teams/acme").await;
        mark(page, "nav").await;
        mark(page, ".team-header").await;
        follow(page, ".team a[href='/teams/zen']", "The work of zen").await;
        assert!(marked(page, "nav").await, "the shell is the same node");
        assert!(
            !marked(page, ".team-header").await,
            "the team's layout is new"
        );
        let header: String = page
            .eval("document.querySelector('.team-header').textContent")
            .await
            .expect("the team's header");
        assert_eq!(header, "Team zen");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_islands_that_arrive_are_brought_to_life() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/second").await;
        follow(page, "nav a[href='/']", "Home").await;
        page.wait_for(
            "window.__standIn.hydrated.includes('PageCounter')",
            UNTIL_SHOWN,
        )
        .await
        .expect("the page's island comes to life");
        let hydrated: Vec<String> = page
            .eval("window.__standIn.hydrated")
            .await
            .expect("reads the stand-in's record");
        assert_eq!(hydrated, ["ShellCounter", "PageCounter"]);
        assert_no_console_error(page);
    })
    .await;
}

/// Dispatches a click on the link `selector` with the mouse event's `init`, and answers whether
/// the event reached the window not cancelled. The window cancels it then, so the browser
/// follows no link and the page stays.
async fn reaches_the_window_uncancelled(page: &Page, selector: &str, init: &str) -> bool {
    page.eval(&format!(
        "(() => {{ \
           let uncancelled = null; \
           addEventListener('click', (event) => {{ \
             uncancelled = !event.defaultPrevented; event.preventDefault(); \
           }}, {{ once: true }}); \
           document.querySelector({}).dispatchEvent(new MouseEvent('click', \
             Object.assign({{ bubbles: true, cancelable: true, view: window }}, {init}))); \
           return uncancelled; \
         }})()",
        literal(selector)
    ))
    .await
    .expect("the click is dispatched")
}

/// Takes a plain click on `#same-app` through to its page, and answers the navigation
/// requests made since the first `before`.
///
/// The navigator sends a navigation's request from inside the click's handler, so a click
/// earlier in the page's life that it wrongly took has sent its request before this one: the
/// requests answered include it, however slow the runner.
async fn navigations_up_to_a_taken_click(page: &Page, before: usize) -> Vec<SeenRequest> {
    follow(page, "#same-app", "Second").await;
    since(page, before).into_iter().filter(navigates).collect()
}

/// Asserts that `navigations` holds only the request of the plain click on `#same-app`.
fn only_the_taken_click(navigations: &[SeenRequest]) {
    assert_eq!(navigations.len(), 1, "{navigations:?}");
    assert!(
        navigations[0].url.ends_with("/second?from=links"),
        "{navigations:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_click_is_taken_over() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        assert!(!reaches_the_window_uncancelled(page, "#same-app", "{}").await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clicks_the_navigator_does_not_take_are_left_to_the_browser() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let before = page.requests().len();
        for (selector, init) in [
            ("#same-app", "{ ctrlKey: true }"),
            ("#same-app", "{ metaKey: true }"),
            ("#same-app", "{ shiftKey: true }"),
            ("#same-app", "{ altKey: true }"),
            ("#same-app", "{ button: 1 }"),
            ("#foreign", "{}"),
            ("#mail", "{}"),
            ("#blank", "{}"),
            ("#download", "{}"),
            ("#external", "{}"),
        ] {
            assert!(
                reaches_the_window_uncancelled(page, selector, init).await,
                "{selector} with {init}"
            );
        }
        only_the_taken_click(&navigations_up_to_a_taken_click(page, before).await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_a_handler_already_cancelled_is_left_alone() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        let _: bool = page
            .eval(
                "(() => { document.querySelector('#same-app').addEventListener('click', \
                 (event) => event.preventDefault(), { once: true }); return true; })()",
            )
            .await
            .expect("the link's own handler is added");
        let before = page.requests().len();
        page.click("#same-app").await.expect("the link is clicked");
        let path: String = page.eval("location.pathname").await.expect("the address");
        assert_eq!(path, "/links");
        only_the_taken_click(&navigations_up_to_a_taken_click(page, before).await);
    })
    .await;
}

/// Opens `/links`, clicks the link `selector` and checks the page whose heading is `heading`
/// arrived by a full page load: a document request, and a new window.
async fn a_full_load_after(page: &Page, fixture: &Fixture, selector: &str, heading: &str) {
    open(page, fixture, "/links").await;
    let _: bool = page
        .eval("(() => { window.__stayed = true; return true; })()")
        .await
        .expect("the window is marked");
    let before = page.requests().len();
    follow(page, selector, heading).await;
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
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_is_no_navigation_render_ends_in_a_full_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_after(page, fixture, "#plain", "Plain").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_shares_no_slot_ends_in_a_full_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        a_full_load_after(page, fixture, "#apart", "Apart").await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_in_fetched_content_never_runs() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        follow(page, "#inert", "Inert").await;
        let ran: bool = page
            .eval("window.__ran === true")
            .await
            .expect("the window is read");
        assert!(!ran, "the fetched page's script did not run");
        assert_no_console_error(page);
    })
    .await;
}
