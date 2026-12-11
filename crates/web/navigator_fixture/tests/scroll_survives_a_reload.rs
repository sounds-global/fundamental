//! Scroll survives a full page load of the entry: a page that is reloaded, or reached again with
//! Back from another site, opens where the person left it, in the window (`/long`) and in the
//! content pane of a fixed shell (`/pane/one`). The positions belong to the tab's entries, not
//! to addresses; what is kept is opaque keys and numbers, for a bounded number of entries; and
//! when the tab's storage is refused, Back still restores and the console says once that a
//! reload will not.

use fundamental_navigator_fixture::{
    Fixture, PANE, Scroller, UNTIL_SHOWN, WINDOW, assert_no_console_error, follow, in_the_browser,
    offset, open, scroll, scroll_to_the_link, shows, step,
};
use fundamental_test_browser::Page;
use serde_json::{Value, json};

/// True once the page's islands are live, after a full page load.
const HYDRATED: &str = "document.documentElement.dataset.hydration === 'complete'";

/// The key the current history entry holds in its state.
const ENTRY_KEY: &str = "history.state['fundamental:entry']";

/// Everything the tab's storage holds, each item's value parsed.
const STORED: &str = "Object.values(sessionStorage).map((value) => JSON.parse(value))";

/// What the console says, once, when the tab's storage is refused.
const NOT_KEPT: &str = "will not survive a reload";

/// More entries than the navigator keeps positions for.
const VISITS: usize = 60;

/// Waits until the page headed `heading` is shown after a full page load, its islands live.
async fn loaded(page: &Page, heading: &str) {
    page.wait_for(HYDRATED, UNTIL_SHOWN)
        .await
        .expect("hydration completes");
    shows(page, heading).await;
}

/// Reloads the page, as the browser's button does, and waits until `heading` is shown again.
async fn reload(page: &Page, heading: &str) {
    page.next_load(async |page: &Page| {
        page.eval::<bool>("(() => { setTimeout(() => location.reload()); return true; })()")
            .await
            .map(|_| ())
    })
    .await
    .expect("the page reloads");
    loaded(page, heading).await;
}

/// Goes to a page of another site, then presses Back, and waits until `heading` is shown again.
async fn away_and_back(page: &Page, heading: &str) {
    page.goto("data:text/html,<h1>Elsewhere</h1>")
        .await
        .expect("another site's page loads");
    shows(page, "Elsewhere").await;
    let _: bool = page
        .eval("(() => { setTimeout(() => history.back()); return true; })()")
        .await
        .expect("the history steps back");
    loaded(page, heading).await;
}

/// Opens the address on screen in a second tab, waits until its islands are live, and answers
/// how far down its window is; the tab is closed then.
async fn second_tab_offset(page: &Page) -> i64 {
    let script = format!(
        "new Promise((resolve, reject) => {{ \
           const tab = window.open(location.href); \
           if (!tab) {{ reject(new Error('no second tab')); return; }} \
           const started = Date.now(); \
           const look = setInterval(() => {{ \
             let live = false; \
             try {{ live = tab.location.href === location.href \
               && tab.document.documentElement.dataset.hydration === 'complete'; }} \
             catch (error) {{ live = false; }} \
             if (live) {{ clearInterval(look); const top = Math.round(tab.scrollY); \
               tab.close(); resolve(top); }} \
             else if (Date.now() - started > {budget}) {{ clearInterval(look); \
               reject(new Error('the second tab never came to life')); }} \
           }}, 50); \
         }})",
        budget = UNTIL_SHOWN.as_millis(),
    );
    let answer = page
        .call(
            "Runtime.evaluate",
            json!({
                "expression": script,
                "awaitPromise": true,
                "returnByValue": true,
                "userGesture": true,
            }),
        )
        .await
        .expect("the second tab opens");
    answer["result"]["value"]
        .as_i64()
        .unwrap_or_else(|| panic!("the second tab's offset: {answer}"))
}

/// Every string in `value`, wherever it is nested.
fn strings(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text.as_str()],
        Value::Array(items) => items.iter().flat_map(strings).collect(),
        Value::Object(fields) => fields.values().flat_map(strings).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

/// Whether `value` holds nothing but arrays, numbers, and opaque keys (32 hex digits).
fn only_keys_and_numbers(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => {
            text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
        }
        Value::Array(items) => items.iter().all(only_keys_and_numbers),
        Value::Null | Value::Bool(_) | Value::Object(_) => false,
    }
}

/// What the tab's storage holds now.
async fn stored(page: &Page) -> Value {
    page.eval(STORED).await.expect("the tab's storage")
}

/// The key of the entry on screen.
async fn entry_key(page: &Page) -> String {
    page.eval(ENTRY_KEY).await.expect("the entry's key")
}

/// Scrolls `scroller` on the page at `path`, headed `heading`, reloads, and asserts it opens
/// where it was.
async fn reload_keeps(
    page: &Page,
    fixture: &Fixture,
    path: &str,
    heading: &str,
    scroller: &Scroller,
) {
    open(page, fixture, path).await;
    scroll(page, scroller, 400).await;
    reload(page, heading).await;
    assert_eq!(
        offset(page, scroller).await,
        400,
        "{heading} after a reload"
    );
    assert_no_console_error(page);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_opens_the_window_where_it_was_left() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        reload_keeps(page, fixture, "/long", "Long", &WINDOW).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_opens_the_content_pane_where_it_was_left() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        reload_keeps(page, fixture, "/pane/one", "Pane one", &PANE).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_from_another_site_opens_where_it_was_left() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        scroll(page, &WINDOW, 400).await;
        away_and_back(page, "Long").await;
        assert_eq!(offset(page, &WINDOW).await, 400);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_tab_on_the_same_address_starts_at_the_top() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        scroll(page, &WINDOW, 400).await;
        reload(page, "Long").await;
        assert_eq!(
            offset(page, &WINDOW).await,
            400,
            "the first tab keeps its place"
        );
        assert_eq!(second_tab_offset(page).await, 0);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_kept_is_only_keys_and_numbers() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/pane/one").await;
        scroll_to_the_link(page, &PANE).await;
        follow(page, "#onward", "Pane two").await;
        scroll(page, &PANE, 200).await;
        reload(page, "Pane two").await;
        let kept = stored(page).await;
        assert!(!strings(&kept).is_empty(), "positions are kept: {kept}");
        assert!(only_keys_and_numbers(&kept), "{kept}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_latest_entries_are_kept() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        let mut left = Vec::with_capacity(VISITS);
        for next in ["Longer", "Long"].into_iter().cycle().take(VISITS) {
            left.push(entry_key(page).await);
            scroll_to_the_link(page, &WINDOW).await;
            follow(page, "#onward", next).await;
        }
        let kept = stored(page).await;
        let keys = strings(&kept);
        let (first, last) = (&left[0], &left[VISITS - 1]);
        assert!(keys.contains(&last.as_str()), "the latest entry is kept");
        assert!(
            !keys.contains(&first.as_str()),
            "the oldest entry is dropped"
        );
        assert!(keys.len() < VISITS, "{} entries kept", keys.len());
        assert_no_console_error(page);
    })
    .await;
}

/// Refuses the tab's storage to every page loaded in `page` from now on.
async fn refuse_storage(page: &Page) {
    page.before_every_load(
        "Object.defineProperty(window, 'sessionStorage', { configurable: true, \
         get() { throw new DOMException('refused', 'SecurityError'); } });",
    )
    .await
    .expect("the tab's storage is refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_tabs_storage_back_still_returns() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        refuse_storage(page).await;
        open(page, fixture, "/long").await;
        let left = scroll_to_the_link(page, &WINDOW).await;
        follow(page, "#onward", "Longer").await;
        step(page, "back", "Long").await;
        assert_eq!(offset(page, &WINDOW).await, left, "Back returns");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_tabs_storage_the_console_says_so_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        refuse_storage(page).await;
        open(page, fixture, "/long").await;
        scroll_to_the_link(page, &WINDOW).await;
        follow(page, "#onward", "Longer").await;
        step(page, "back", "Long").await;
        step(page, "forward", "Longer").await;
        let said = page
            .console()
            .iter()
            .filter(|line| line.text.contains(NOT_KEPT))
            .count();
        assert_eq!(said, 1, "{:?}", page.console());
        assert_no_console_error(page);
    })
    .await;
}
