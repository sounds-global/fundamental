//! A `GET` form is sent as a link is followed: its fields are the query string of its action,
//! the page at that address is shown without a document request, and the history is right. What
//! the navigator must not touch stays the browser's.
//!
//! `/search` holds a form for each case; its forms go to `/filtered`, which shows its query
//! string.

use fundamental_navigator_fixture::{
    Fixture, UNTIL_SHOWN, assert_no_console_error, assert_no_document_since, in_the_browser,
    literal, open, run,
};
use fundamental_test_browser::Page;
use serde_json::Value;

/// Values that must reach the address as the browser writes them: `&`, `#`, a non-ASCII letter,
/// a space and markup.
const AWKWARD: &str = "a&b #c é <script>window.__ran = true</script>";

/// Starts recording, in `window.__seen`, each state the navigation event reports.
async fn watch_navigation(page: &Page) {
    run(
        page,
        "window.__seen = []; document.addEventListener('fundamental:navigation', (event) => { \
         const { state, cause, outcome } = event.detail; \
         window.__seen.push([state, cause, outcome ?? ''].join(':')); })",
    )
    .await;
}

/// What [`watch_navigation`] recorded.
async fn navigation_seen(page: &Page) -> Vec<String> {
    page.eval("window.__seen").await.expect("the events")
}

/// Waits until the page at `path` is shown and the navigation has ended.
async fn until_at(page: &Page, path: &str) {
    page.wait_for(
        &format!(
            "location.pathname === {} && \
             document.documentElement.getAttribute('data-navigation') !== 'pending' && \
             document.readyState === 'complete'",
            literal(path)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page is shown");
}

/// Sets the text of the field `selector`.
async fn set_field(page: &Page, selector: &str, value: &str) {
    run(
        page,
        &format!(
            "document.querySelector({}).value = {}",
            literal(selector),
            literal(value)
        ),
    )
    .await;
}

/// The address and history length the page is at.
async fn at(page: &Page) -> Value {
    page.eval("({ search: location.search, path: location.pathname, history: history.length })")
        .await
        .expect("the address is read")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_sent_with_its_button_shows_its_page_in_place() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        page.type_into("#plain-q", "hello").await.expect("typing");
        let before = at(page).await;
        let requests = page.requests().len();
        watch_navigation(page).await;
        page.click("#plain-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/filtered").await;
        let after = at(page).await;
        assert_eq!(after["search"], "?q=hello", "{after}");
        assert_eq!(
            after["history"].as_u64(),
            before["history"].as_u64().map(|length| length + 1),
            "one entry was added: {after}"
        );
        let query: String = page
            .eval("document.querySelector('.query').textContent")
            .await
            .expect("the page's query");
        assert_eq!(query, "q=hello");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_sent_with_enter_shows_its_page_in_place() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        page.type_into("#plain-q", "hello").await.expect("typing");
        let requests = page.requests().len();
        page.press("Enter").await.expect("Enter is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(at(page).await["search"], "?q=hello");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_pressed_button_is_in_the_query_string() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        page.click("#by-title")
            .await
            .expect("the button is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(at(page).await["search"], "?q=rust&sort=title");
        open(page, fixture, "/search").await;
        page.click("#by-date").await.expect("the button is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(at(page).await["search"], "?q=rust&order=date");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_formaction_decides_where_the_form_goes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        let requests = page.requests().len();
        page.click("#elsewhere")
            .await
            .expect("the button is pressed");
        until_at(page, "/second").await;
        assert_eq!(at(page).await["search"], "?q=rust&sort=other");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_in_a_dialog_is_sent_as_any_other() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        run(page, "document.querySelector('#dialog').showModal()").await;
        let requests = page.requests().len();
        page.click("#in-dialog-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(at(page).await["search"], "?q=dialog");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_events_name_the_cause_form() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        watch_navigation(page).await;
        page.click("#plain-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(
            navigation_seen(page).await,
            ["pending:form:", "idle:form:swap"]
        );
        let declared: String = page
            .eval("document.documentElement.getAttribute('data-navigation')")
            .await
            .expect("the state");
        assert_eq!(declared, "idle");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_the_navigators_is_left_to_the_browser() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        watch_navigation(page).await;
        // The last listener of the event's path: it records whether the navigator cancelled the
        // submit, then cancels it itself, so the browser sends nothing.
        run(
            page,
            "window.__submits = []; window.addEventListener('submit', (event) => { \
             window.__submits.push([event.target.id, event.defaultPrevented]); \
             event.preventDefault(); })",
        )
        .await;
        // A handler that cancels the submit first wins.
        run(
            page,
            "document.querySelector('#plain').addEventListener('submit', (event) => \
             event.preventDefault())",
        )
        .await;
        for id in ["plain", "targeted", "foreign", "posted", "directed"] {
            run(
                page,
                &format!("document.querySelector('#{id}').requestSubmit()"),
            )
            .await;
        }
        // An image button is the submitter of its form.
        page.click("#pictured-go")
            .await
            .expect("the image button is pressed");
        let submits: Vec<(String, bool)> = page.eval("window.__submits").await.expect("submits");
        assert_eq!(
            submits,
            [
                ("plain".to_owned(), true),
                ("targeted".to_owned(), false),
                ("foreign".to_owned(), false),
                ("posted".to_owned(), false),
                ("directed".to_owned(), false),
                ("pictured".to_owned(), false),
            ],
            "only a submit the navigator takes is cancelled by it; a handler's own is the first"
        );
        assert_eq!(
            navigation_seen(page).await,
            Vec::<String>::new(),
            "no navigation started"
        );
        assert_eq!(at(page).await["path"], "/search");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_form_closes_its_dialog_and_makes_no_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        watch_navigation(page).await;
        run(page, "document.querySelector('#dialog').showModal()").await;
        let requests = page.requests().len();
        page.click("#closer-go")
            .await
            .expect("the button is pressed");
        page.wait_for("!document.querySelector('#dialog').open", UNTIL_SHOWN)
            .await
            .expect("the dialog is closed by the browser");
        assert_eq!(navigation_seen(page).await, Vec::<String>::new());
        assert_eq!(page.requests().len(), requests, "no request was made");
        assert_eq!(at(page).await["path"], "/search");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_the_navigator_takes_is_cancelled_by_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        run(
            page,
            "window.__submits = []; window.addEventListener('submit', (event) => { \
             window.__submits.push([event.target.id, event.defaultPrevented]); })",
        )
        .await;
        run(page, "document.querySelector('#plain').requestSubmit()").await;
        until_at(page, "/filtered").await;
        let submits: Vec<(String, bool)> = page.eval("window.__submits").await.expect("submits");
        assert_eq!(submits, [("plain".to_owned(), true)]);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_browsers_validation_still_blocks_an_empty_required_field() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/search").await;
        watch_navigation(page).await;
        run(
            page,
            "window.__submits = 0; window.addEventListener('submit', () => { window.__submits += 1; })",
        )
        .await;
        let requests = page.requests().len();
        page.click("#required-go").await.expect("the button is pressed");
        // A frame later, in which a navigation would have started.
        run(page, "void document.body.offsetHeight").await;
        let submits: u32 = page.eval("window.__submits").await.expect("submits");
        assert_eq!(submits, 0, "an invalid form fires no submit event");
        assert_eq!(navigation_seen(page).await, Vec::<String>::new());
        assert_eq!(page.requests().len(), requests, "no request was made");
        assert_eq!(at(page).await["path"], "/search");
        assert_no_console_error(page);
    })
    .await;
}

/// Sends `/search`'s plain form with [`AWKWARD`] in its field, and answers the address it ended
/// on and the markup the page holds of the value.
async fn send_the_awkward_value(page: &Page) -> (String, Value) {
    set_field(page, "#plain-q", AWKWARD).await;
    run(page, "document.querySelector('#plain').requestSubmit()").await;
    until_at(page, "/filtered").await;
    let address: String = page.eval("location.href").await.expect("the address");
    let shown: Value = page
        .eval(
            "({ text: document.querySelector('.query').textContent, \
             scripts: document.querySelectorAll('main script').length, \
             ran: window.__ran === true })",
        )
        .await
        .expect("the page is read");
    (address, shown)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_address_is_the_one_the_browser_gives_with_scripting_off() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        page.scripting(false).await.expect("scripting off");
        page.goto(&fixture.url("/search")).await.expect("loads");
        let (plain, plain_shown) = send_the_awkward_value(page).await;

        page.scripting(true).await.expect("scripting on");
        open(page, fixture, "/search").await;
        let requests = page.requests().len();
        let (navigated, navigated_shown) = send_the_awkward_value(page).await;

        assert_eq!(navigated, plain, "the same address");
        assert!(plain.contains("%26") && plain.contains("%23"), "{plain}");
        assert!(
            plain.contains("%C3%A9") && plain.contains("%3Cscript%3E"),
            "{plain}"
        );
        assert_eq!(navigated_shown, plain_shown, "the same page");
        assert_eq!(navigated_shown["scripts"], 0, "{navigated_shown}");
        assert_eq!(navigated_shown["ran"], false, "{navigated_shown}");
        assert_no_document_since(page, requests);
    })
    .await;
}
