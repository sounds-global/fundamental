//! A link's page is fetched ahead when the pointer rests on the link, or the link is touched or
//! focused, and kept in the tab's memory for a short time: the click then makes no new request.
//!
//! The test controls the clock: the page's `Date.now` is moved forward by the test, so no test
//! waits ten seconds. A request ahead is a navigation request the navigator made itself, which
//! the tests count by its header and its address.

use fundamental::web::NAVIGATE_HEADER;
use fundamental_navigator_fixture::{
    Fixture, LET_GO, assert_no_console_error, assert_no_document_since, follow, in_the_browser,
    literal, mark_the_window, open, path, shows, the_window_stayed,
};
use fundamental_test_browser::{Page, ResourceType, SeenRequest};

/// The link to `/second`, in the sidebar of every page.
const SECOND: &str = "nav a[href='/second']";

/// Runs `script` in the page.
async fn act(page: &Page, script: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ {script}; return true; }})()"))
        .await
        .expect("the page runs the script");
}

/// Lets `milliseconds` pass in the page.
async fn pause(page: &Page, milliseconds: u32) {
    let _: bool = page
        .eval(&format!(
            "new Promise((done) => setTimeout(() => done(true), {milliseconds}))"
        ))
        .await
        .expect("the page waits");
}

/// The pointer comes onto the link `selector`, as a mouse does.
async fn point_at(page: &Page, selector: &str) {
    act(
        page,
        &format!(
            "document.querySelector({}).dispatchEvent(new PointerEvent('pointerover', \
             {{ bubbles: true, pointerType: 'mouse' }}))",
            literal(selector)
        ),
    )
    .await;
}

/// The pointer leaves the link `selector`.
async fn point_away(page: &Page, selector: &str) {
    act(
        page,
        &format!(
            "document.querySelector({}).dispatchEvent(new PointerEvent('pointerout', \
             {{ bubbles: true, pointerType: 'mouse' }}))",
            literal(selector)
        ),
    )
    .await;
}

/// The page's clock moves `milliseconds` ahead of the real one, from now on.
async fn move_the_clock(page: &Page, milliseconds: u32) {
    act(
        page,
        &format!(
            "if (!window.__real) {{ window.__real = Date.now.bind(Date); window.__skew = 0; \
             Date.now = () => window.__real() + window.__skew; }} \
             window.__skew += {milliseconds}"
        ),
    )
    .await;
}

/// Adds a link to `href` to the page, with `attributes` (such as `target=\"_blank\"`), and
/// answers its selector.
async fn add_link(page: &Page, id: &str, href: &str, attributes: &str) -> String {
    act(
        page,
        &format!(
            "document.body.insertAdjacentHTML('beforeend', \
             {})",
            literal(&format!(
                "<a id=\"{id}\" href=\"{href}\" {attributes}>{id}</a>"
            ))
        ),
    )
    .await;
    format!("#{id}")
}

/// The navigation requests made for an address that ends in `ending`, in the order sent.
fn asked(page: &Page, ending: &str) -> Vec<SeenRequest> {
    page.requests()
        .into_iter()
        .filter(|request| {
            request.url.ends_with(ending)
                && request.resource == ResourceType::Fetch
                && request.header(NAVIGATE_HEADER).is_some()
        })
        .collect()
}

/// Waits until `count` navigation requests were made for an address that ends in `ending`.
async fn until_asked(page: &Page, ending: &str, count: usize) {
    for _ in 0..100 {
        if asked(page, ending).len() >= count {
            return;
        }
        pause(page, 50).await;
    }
    panic!("{count} requests for {ending}: {:?}", asked(page, ending));
}

/// Waits long enough for a request ahead, were one to be made, to have been.
async fn quiet(page: &Page) {
    pause(page, 700).await;
}

/// Goes Back to the home page.
async fn back_home(page: &Page) {
    act(page, "history.back()").await;
    shows(page, "Home").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rested_pointer_fetches_the_page_and_the_click_uses_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        mark_the_window(page).await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        let before = page.requests().len();
        follow(page, SECOND, "Second").await;
        assert_eq!(asked(page, "/second").len(), 1, "the click asked nothing");
        assert_eq!(path(page).await, "/second");
        assert!(
            the_window_stayed(page).await,
            "the page was not loaded whole"
        );
        assert_no_document_since(page, before);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_touch_and_focus_fetch_the_page_the_same_way() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        act(
            page,
            &format!(
                "document.querySelector({}).dispatchEvent(new Event('touchstart', \
                 {{ bubbles: true }}))",
                literal(SECOND)
            ),
        )
        .await;
        until_asked(page, "/second", 1).await;
        follow(page, SECOND, "Second").await;
        assert_eq!(asked(page, "/second").len(), 1, "the click after a touch");

        let slow = add_link(page, "focused", "/ready", "").await;
        act(
            page,
            &format!("document.querySelector({}).focus()", literal(&slow)),
        )
        .await;
        until_asked(page, "/ready", 1).await;
        follow(page, &slow, "Ready").await;
        assert_eq!(asked(page, "/ready").len(), 1, "the click after focus");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pointer_that_only_passes_makes_no_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        point_at(page, SECOND).await;
        point_away(page, SECOND).await;
        quiet(page).await;
        assert!(asked(page, "/second").is_empty(), "{:?}", page.requests());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_page_is_used_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        follow(page, SECOND, "Second").await;
        back_home(page).await;
        follow(page, SECOND, "Second").await;
        assert_eq!(asked(page, "/second").len(), 2, "a later click asks again");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_page_is_not_used_after_ten_seconds() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        move_the_clock(page, 0).await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        move_the_clock(page, 9_000).await;
        point_away(page, SECOND).await;
        move_the_clock(page, 2_000).await;
        follow(page, SECOND, "Second").await;
        assert_eq!(asked(page, "/second").len(), 2, "an old page is not used");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_fetched_a_moment_ago_is_used() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        move_the_clock(page, 0).await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        move_the_clock(page, 9_000).await;
        follow(page, SECOND, "Second").await;
        assert_eq!(asked(page, "/second").len(), 1, "a recent page is used");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_request_is_made_for_an_address() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        for _ in 0..3 {
            point_at(page, SECOND).await;
            pause(page, 200).await;
            point_away(page, SECOND).await;
        }
        quiet(page).await;
        assert_eq!(asked(page, "/second").len(), 1, "{:?}", page.requests());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_few_requests_are_under_way_at_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        act(
            page,
            "for (let n = 0; n < 100; n += 1) { \
               const link = document.createElement('a'); \
               link.href = `/slow?n=${n}`; link.textContent = `slow ${n}`; \
               document.body.append(link); \
               link.dispatchEvent(new Event('touchstart', { bubbles: true })); \
             }",
        )
        .await;
        quiet(page).await;
        let under_way = page
            .requests()
            .into_iter()
            .filter(|request| {
                request.url.contains("/slow?n=")
                    && request.header(NAVIGATE_HEADER).is_some()
                    && request.status.is_none()
            })
            .count();
        assert_eq!(under_way, 3, "{:?}", page.requests());
        reqwest::get(fixture.url(LET_GO))
            .await
            .and_then(reqwest::Response::error_for_status)
            .expect("the held answers are let go");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_fetched_when_the_browser_asks_to_save_data() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        act(
            page,
            "Object.defineProperty(navigator, 'connection', { value: { saveData: true } })",
        )
        .await;
        point_at(page, SECOND).await;
        quiet(page).await;
        assert!(asked(page, "/second").is_empty(), "{:?}", page.requests());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_the_navigator_would_not_take_is_not_fetched() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = page.requests().len();
        let links = [
            add_link(page, "blank", "/second?a=1", "target=\"_blank\"").await,
            add_link(page, "download", "/second?a=2", "download").await,
            add_link(page, "external", "/second?a=3", "rel=\"external\"").await,
            add_link(page, "foreign", "http://localhost:1/second", "").await,
            add_link(page, "mail", "mailto:someone@example.com", "").await,
            add_link(page, "fragment", "#part", "").await,
        ];
        for link in &links {
            point_at(page, link).await;
        }
        quiet(page).await;
        assert!(
            page.requests()
                .into_iter()
                .skip(before)
                .all(|request| request.header(NAVIGATE_HEADER).is_none()),
            "{:?}",
            page.requests()
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_not_to_trust_is_dropped_without_a_trace() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let guarded = add_link(page, "guarded", "/guarded", "").await;
        point_at(page, &guarded).await;
        until_asked(page, "/guarded", 1).await;
        quiet(page).await;
        assert_eq!(asked(page, "/guarded")[0].status, Some(401));
        // The browser words a 401 itself; the navigator says nothing about it.
        assert!(
            page.console()
                .iter()
                .all(|line| !line.text.contains("fundamental:")),
            "{:?}",
            page.console()
        );
        page.click(&guarded).await.expect("the link is clicked");
        until_asked(page, "/guarded", 2).await;
        page.wait_for(
            "location.pathname === '/guarded' && document.querySelector('h1')?.textContent === 'Sign in first'",
            fundamental_navigator_fixture::UNTIL_SHOWN,
        )
        .await
        .expect("the gate is loaded whole, as with nothing fetched");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fetching_ahead_changes_nothing_to_see() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let entries: u32 = page.eval("history.length").await.expect("the history");
        let state: String = page
            .eval("document.documentElement.getAttribute('data-navigation')")
            .await
            .expect("the state");
        act(
            page,
            "window.__events = 0; \
             for (const name of ['fundamental:navigation', 'fundamental:navigate', 'popstate']) \
               document.addEventListener(name, () => { window.__events += 1; })",
        )
        .await;
        mark_the_window(page).await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        quiet(page).await;
        assert_eq!(
            page.eval::<String>("document.documentElement.getAttribute('data-navigation')")
                .await
                .expect("the state"),
            state
        );
        assert_eq!(state, "idle");
        assert_eq!(
            page.eval::<u32>("history.length")
                .await
                .expect("the history"),
            entries
        );
        assert_eq!(
            page.eval::<u32>("window.__events").await.expect("events"),
            0
        );
        assert_eq!(path(page).await, "/");
        assert!(the_window_stayed(page).await);
        assert_no_console_error(page);
    })
    .await;
}
