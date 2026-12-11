//! A page fetched ahead is never shown after something was written: a form that is sent, or an
//! island's mutation that went through, drops every page fetched ahead, so the page a person
//! opens next is asked for again and shows what they saved. A person who signed out never sees a
//! page fetched while they were signed in: the attacker's order is tried here, the page fetched
//! ahead first, the session ended, the link clicked after.

use fundamental::web::NAVIGATE_HEADER;
use fundamental_navigator_fixture::{
    Fixture, Islands, READER, SESSION_COOKIE, UNTIL_SHOWN, assert_no_console_error, in_the_browser,
    in_the_browser_with, literal, open, path, shows,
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

/// The pointer rests on the link `selector`, and its page is fetched ahead.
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

/// Waits until `count` navigation requests were made for an address that ends in `ending`, and
/// the last one was answered.
async fn until_asked(page: &Page, ending: &str, count: usize) {
    for _ in 0..100 {
        let asked = asked(page, ending);
        if asked.len() >= count && asked.iter().all(|request| request.status.is_some()) {
            return;
        }
        pause(page, 50).await;
    }
    panic!("{count} requests for {ending}: {:?}", asked(page, ending));
}

/// Waits until `condition` holds in the page.
async fn until(page: &Page, condition: &str) {
    page.wait_for(condition, UNTIL_SHOWN)
        .await
        .unwrap_or_else(|error| panic!("{condition}: {error}"));
}

/// Whether the write to `/written` was sent and answered.
fn written(page: &Page) -> bool {
    page.requests().into_iter().any(|request| {
        request.method == "POST" && request.url.ends_with("/written") && request.status == Some(200)
    })
}

/// Waits until the write to `/written` was answered.
async fn until_written(page: &Page) {
    for _ in 0..100 {
        if written(page) {
            return;
        }
        pause(page, 50).await;
    }
    panic!("no write to /written: {:?}", page.requests());
}

/// Waits long enough for a request, were one to be made, to have been.
async fn quiet(page: &Page) {
    pause(page, 700).await;
}

/// Opens `/post`, rests the pointer on the link to `/second` and waits for its page.
async fn fetch_second_from_post(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/post").await;
    point_at(page, SECOND).await;
    until_asked(page, "/second", 1).await;
}

/// Clicks the link to `/second`, and waits for its page.
async fn click_second(page: &Page) {
    page.click(SECOND).await.expect("the link is clicked");
    until(
        page,
        "location.pathname === '/second' && document.querySelector('h1')?.textContent === 'Second'",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_form_that_is_sent_drops_the_page_fetched_ahead() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        fetch_second_from_post(page, fixture).await;
        page.click("#redirecting-go")
            .await
            .expect("the form is sent");
        until(page, "location.search === '?from=post'").await;
        click_second(page).await;
        assert_eq!(
            asked(page, "/second").len(),
            2,
            "the click made a new request: {:?}",
            page.requests()
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_get_form_that_is_sent_drops_the_page_fetched_ahead() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        fetch_second_from_post(page, fixture).await;
        page.click("#redirecting-get")
            .await
            .expect("the form is sent");
        until(page, "location.pathname === '/filtered'").await;
        click_second(page).await;
        assert_eq!(asked(page, "/second").len(), 2, "{:?}", page.requests());
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_the_navigator_leaves_to_an_island_still_drops_the_page_fetched_ahead() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        fetch_second_from_post(page, fixture).await;
        // An island's own handler takes the form over and cancels the event: no navigation.
        act(
            page,
            "document.querySelector('#plain').addEventListener('submit', \
             (event) => event.preventDefault(), { capture: true })",
        )
        .await;
        page.click("#plain-go").await.expect("the form is sent");
        pause(page, 300).await;
        click_second(page).await;
        assert_eq!(asked(page, "/second").len(), 2, "{:?}", page.requests());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_signs_out_never_sees_a_page_fetched_while_signed_in() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        act(
            page,
            &format!(
                "document.cookie = {}",
                literal(&format!("{SESSION_COOKIE}={READER}; path=/"))
            ),
        )
        .await;
        point_at(page, "#to-guarded").await;
        until_asked(page, "/guarded", 1).await;
        assert_eq!(
            asked(page, "/guarded")[0].status,
            Some(200),
            "signed in, the page was fetched"
        );

        page.click("#signing-out-go")
            .await
            .expect("the sign-out form is sent");
        until(
            page,
            &format!("location.pathname === '/post' && !document.cookie.includes('{SESSION_COOKIE}=')"),
        )
        .await;

        page.click("#to-guarded").await.expect("the link is clicked");
        until(
            page,
            "location.pathname === '/guarded' && document.querySelector('h1')?.textContent === 'Sign in first'",
        )
        .await;
        assert!(
            asked(page, "/guarded").len() >= 2,
            "the click asked again: {:?}",
            page.requests()
        );
        assert_eq!(
            asked(page, "/guarded")[1].status,
            Some(401),
            "signed out, the page was refused"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_announced_with_nothing_fetched_does_nothing() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = page.requests().len();
        let lines = page.console().len();
        act(
            page,
            "document.dispatchEvent(new CustomEvent('fundamental:write'))",
        )
        .await;
        quiet(page).await;
        assert_eq!(page.requests().len(), before, "{:?}", page.requests());
        assert_eq!(page.console().len(), lines, "{:?}", page.console());
        assert_eq!(path(page).await, "/");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_that_is_announced_drops_the_page_fetched_ahead() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        point_at(page, SECOND).await;
        until_asked(page, "/second", 1).await;
        act(
            page,
            "document.dispatchEvent(new CustomEvent('fundamental:write'))",
        )
        .await;
        page.click(SECOND).await.expect("the link is clicked");
        shows(page, "Second").await;
        assert_eq!(asked(page, "/second").len(), 2, "{:?}", page.requests());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_islands_mutation_that_succeeds_drops_the_page_fetched_ahead() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/saving").await;
        point_at(page, "#written").await;
        until_asked(page, "/written", 1).await;

        page.click(".save").await.expect("the save is clicked");
        until_written(page).await;
        pause(page, 300).await;

        page.click("#written").await.expect("the link is clicked");
        until(
            page,
            "location.pathname === '/written' && document.querySelector('.writes')?.textContent === 'Writes: 1'",
        )
        .await;
        assert_eq!(
            asked(page, "/written").len(),
            2,
            "the click made a new request: {:?}",
            page.requests()
        );
        assert_no_console_error(page);
    })
    .await;
}
