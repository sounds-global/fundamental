//! A change of the query string alone, or a click on the address already shown, updates the page
//! in place: nothing is swapped, the scroll offset, the focus and the text being typed stay, and
//! the history is right.
//!
//! `/list` is a long list with a filter link and a text field.

use fundamental_navigator_fixture::{
    Fixture, UNTIL_SHOWN, assert_no_console_error, assert_no_document_since, in_the_browser, mark,
    marked, open, stand_in_record,
};
use fundamental_test_browser::Page;
use serde_json::Value;

/// Runs `script`, a statement, for its effect on the page.
async fn run(page: &Page, script: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ {script}; return true; }})()"))
        .await
        .expect("the script runs");
}

/// Clicks the link `selector` from a script, which moves neither focus nor the page, and
/// waits until the navigation it starts has ended.
async fn click(page: &Page, selector: &str) {
    run(
        page,
        &format!("document.querySelector('{selector}').click()"),
    )
    .await;
    page.wait_for(
        "document.documentElement.getAttribute('data-navigation') === 'idle'",
        UNTIL_SHOWN,
    )
    .await
    .expect("the navigation ends");
}

/// Waits until the page's `.query` paragraph reads `query`.
async fn until_query(page: &Page, query: &str) {
    page.wait_for(
        &format!("document.querySelector('.query')?.textContent.trim() === '{query}'"),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page shows the query");
}

/// What the page reads: how far down it is scrolled, the field's text, selection and whether it
/// has focus, how many items it lists, its history's length and its query string.
async fn read(page: &Page) -> Value {
    page.eval(
        "(() => { const field = document.querySelector('#search'); \
         return { scroll: Math.round(window.scrollY), value: field.value, \
         selection: [field.selectionStart, field.selectionEnd], \
         focused: document.activeElement === field, \
         items: document.querySelectorAll('.items li').length, \
         history: history.length, search: location.search }; })()",
    )
    .await
    .expect("the page is read")
}

/// Types in the field, selects part of its text and scrolls the page down.
async fn type_and_scroll(page: &Page) {
    page.type_into("#search", "hello").await.expect("typing");
    run(
        page,
        "document.querySelector('#search').setSelectionRange(1, 3); window.scrollTo(0, 1000)",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filter_keeps_the_scroll_the_text_and_the_focus() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list").await;
        type_and_scroll(page).await;
        let before = read(page).await;
        assert_eq!(before["scroll"], 1000, "{before}");
        let requests = page.requests().len();
        click(page, "#filter").await;
        until_query(page, "filter=short").await;
        let after = read(page).await;
        assert_eq!(after["items"], 500, "the list is filtered: {after}");
        assert_eq!(after["scroll"], before["scroll"], "{after}");
        assert_eq!(after["value"], "hello", "{after}");
        assert_eq!(after["selection"], serde_json::json!([1, 3]), "{after}");
        assert_eq!(after["focused"], true, "{after}");
        assert_eq!(after["search"], "?filter=short", "{after}");
        assert_eq!(
            after["history"].as_u64(),
            before["history"].as_u64().map(|length| length + 1),
            "one entry was added"
        );
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_undoes_the_filter_in_place() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list").await;
        type_and_scroll(page).await;
        click(page, "#filter").await;
        until_query(page, "filter=short").await;
        let requests = page.requests().len();
        run(page, "history.back()").await;
        until_query(page, "").await;
        let after = read(page).await;
        assert_eq!(after["items"], 1000, "the list is whole again: {after}");
        assert_eq!(after["search"], "", "{after}");
        assert_eq!(after["value"], "hello", "{after}");
        assert_eq!(after["scroll"], 1000, "{after}");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_with_the_same_props_keeps_its_node_and_one_with_other_props_is_replaced() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list").await;
        let kept = "main leptos-island[data-component*='PageCounter']";
        let changed = "main leptos-island[data-component*='ShellSection']";
        mark(page, kept).await;
        mark(page, changed).await;
        click(page, "#filter").await;
        until_query(page, "filter=short").await;
        assert!(marked(page, kept).await, "same props: the same node");
        assert!(!marked(page, changed).await, "other props: a new node");
        let (hydrated, disposed) = stand_in_record(page).await;
        let count = |names: &[String], name: &str| names.iter().filter(|n| *n == name).count();
        assert_eq!(count(&hydrated, "PageCounter"), 1, "{hydrated:?}");
        assert_eq!(count(&disposed, "PageCounter"), 0, "{disposed:?}");
        assert_eq!(count(&hydrated, "ShellSection"), 2, "{hydrated:?}");
        assert_eq!(count(&disposed, "ShellSection"), 1, "{disposed:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_on_a_gone_element_goes_to_what_replaced_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list").await;
        run(page, "document.querySelector('#filter').focus()").await;
        click(page, "#filter").await;
        until_query(page, "filter=short").await;
        let focused: String = page
            .eval("document.activeElement.id")
            .await
            .expect("the focused element");
        assert_eq!(focused, "clear", "focus is on the link that took its place");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_on_a_gone_element_with_no_replacement_never_goes_to_nothing() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list?filter=short").await;
        run(page, "document.querySelector('#clear').focus()").await;
        click(page, "#clear").await;
        until_query(page, "").await;
        let focused: String = page
            .eval("document.activeElement.id")
            .await
            .expect("the focused element");
        assert_eq!(focused, "filter");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_on_the_address_shown_patches_in_place_and_adds_no_entry() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list?filter=short").await;
        run(page, "window.scrollTo(0, 500)").await;
        let before = read(page).await;
        let requests = page.requests().len();
        click(page, "#again").await;
        let after = read(page).await;
        assert_eq!(after["history"], before["history"], "{after}");
        assert_eq!(after["scroll"], 500, "{after}");
        assert_eq!(after["search"], "?filter=short", "{after}");
        assert_eq!(after["items"], 500, "{after}");
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_event_names_the_outcome_patch() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/list").await;
        run(
            page,
            "window.__seen = []; document.addEventListener('fundamental:navigation', (event) => { \
             const { state, cause, outcome } = event.detail; \
             window.__seen.push([state, cause, outcome ?? ''].join(':')); })",
        )
        .await;
        click(page, "#filter").await;
        let seen: Vec<String> = page.eval("window.__seen").await.expect("the events");
        assert_eq!(seen, ["pending:link:", "idle:link:patch"]);
        assert_no_console_error(page);
    })
    .await;
}
