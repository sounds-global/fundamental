//! After a navigation the shell follows the new page in place: the active link, the breadcrumb,
//! the count and the section's sub-menu show the new page's values, while every node that exists
//! in both pages stays the same node.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, assert_no_console_error, in_the_browser, open};
use fundamental_test_browser::Page;

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// The shell's own markup, its content left out: the top bar and the sidebar.
const SHELL_HTML: &str = "document.querySelector('.shell > header').outerHTML \
     + document.querySelector('.shell > nav').outerHTML";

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

/// Runs `script`, a statement, for its effect on the page.
async fn run(page: &Page, script: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ {script}; return true; }})()"))
        .await
        .expect("the script runs");
}

/// Puts a mark on the first element `selector` matches: a property of the node itself, which
/// no other node built from the same HTML carries.
async fn mark(page: &Page, selector: &str) {
    run(
        page,
        &format!(
            "document.querySelector({}).__mark = 'kept'",
            literal(selector)
        ),
    )
    .await;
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

/// The text of the first element `selector` matches, or `null` when none does.
async fn text(page: &Page, selector: &str) -> Option<String> {
    page.eval(&format!(
        "document.querySelector({})?.textContent ?? null",
        literal(selector)
    ))
    .await
    .expect("the text is read")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_active_link_follows_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let current: Vec<String> = page
            .eval("[...document.querySelectorAll('nav [aria-current]')].map((a) => a.textContent)")
            .await
            .expect("the active links are read");
        assert_eq!(current, ["Second"]);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_breadcrumb_and_the_count_follow_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        assert_eq!(
            text(page, ".breadcrumb").await.as_deref(),
            Some("HomePeople")
        );
        assert_eq!(text(page, ".count").await.as_deref(), Some("2"));
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shell_is_what_a_page_load_of_the_new_address_renders() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        let navigated: String = page.eval(SHELL_HTML).await.expect("the shell is read");
        open(page, fixture, "/people/ada").await;
        let loaded: String = page.eval(SHELL_HTML).await.expect("the shell is read");
        assert_eq!(navigated, loaded);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sidebar_keeps_its_node_and_its_scroll_offset() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        run(
            page,
            // A constructed sheet, which the page's content security policy admits where it
            // refuses an inline `<style>`.
            "const sheet = new CSSStyleSheet(); \
             sheet.replaceSync('nav { display: block; max-height: 2em; overflow: auto } \
             nav a { display: block }'); \
             document.adoptedStyleSheets = [sheet]; \
             document.querySelector('nav').scrollTop = 20",
        )
        .await;
        mark(page, "nav").await;
        let offset = async || -> f64 {
            page.eval("document.querySelector('nav').scrollTop")
                .await
                .expect("the sidebar's offset is read")
        };
        let before = offset().await;
        assert!(before > 0.0, "the sidebar is scrolled");
        // Clicked from a script: the browser's own click would scroll the link into view.
        run(
            page,
            "document.querySelector(\"nav a[href='/second']\").click()",
        )
        .await;
        page.wait_for(
            "document.querySelector('h1')?.textContent === 'Second'",
            UNTIL_SHOWN,
        )
        .await
        .expect("the new page is shown");
        assert!(marked(page, "nav").await, "the sidebar is the same node");
        let after = offset().await;
        assert!(
            (after - before).abs() < 1.0,
            "the sidebar scrolled from {before} to {after}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn entering_the_section_adds_its_sub_menu_and_the_siblings_after_it_stay() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        mark(page, "nav a[href='/teams/acme']").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        let items: Vec<String> = page
            .eval("[...document.querySelectorAll('nav a.sub-menu')].map((a) => a.textContent)")
            .await
            .expect("the sub-menu is read");
        assert_eq!(items, ["Ada", "Grace"]);
        assert!(
            marked(page, "nav a[href='/teams/acme']").await,
            "the link after the sub-menu is the same node"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_section_removes_its_sub_menu_and_the_siblings_after_it_stay() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        mark(page, "nav a[href='/teams/acme']").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let left: bool = page
            .eval("document.querySelector('nav a.sub-menu') === null")
            .await
            .expect("the sidebar is read");
        assert!(left, "the sub-menu is gone");
        assert!(
            marked(page, "nav a[href='/teams/acme']").await,
            "the link after the sub-menu is the same node"
        );
        assert_no_console_error(page);
    })
    .await;
}

/// The text of every active link in the sidebar.
async fn active_links(page: &Page) -> Vec<String> {
    page.eval("[...document.querySelectorAll('nav [aria-current]')].map((a) => a.textContent)")
        .await
        .expect("the active links are read")
}

/// The text of every item of the sidebar's sub-menu.
async fn sub_menu(page: &Page) -> Vec<String> {
    page.eval("[...document.querySelectorAll('nav a.sub-menu')].map((a) => a.textContent)")
        .await
        .expect("the sub-menu is read")
}

#[tokio::test(flavor = "multi_thread")]
async fn entering_the_section_from_the_link_after_its_sub_menu_keeps_that_link() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        // The link after the sub-menu is the active one here, so its markup changes.
        open(page, fixture, "/teams/acme").await;
        mark(page, "nav a[href='/teams/acme']").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        assert_eq!(sub_menu(page).await, ["Ada", "Grace"]);
        assert!(
            marked(page, "nav a[href='/teams/acme']").await,
            "the link after the sub-menu is the same node"
        );
        assert_eq!(active_links(page).await, ["People"]);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_section_for_the_link_after_its_sub_menu_keeps_that_link() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        mark(page, "nav a[href='/teams/acme']").await;
        mark(page, "nav a[href='/links']").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        assert_eq!(sub_menu(page).await, Vec::<String>::new());
        assert!(
            marked(page, "nav a[href='/teams/acme']").await,
            "the link after the sub-menu is the same node"
        );
        assert!(
            marked(page, "nav a[href='/links']").await,
            "the link after it is the same node"
        );
        assert_eq!(active_links(page).await, ["Teams"]);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn entering_the_section_keeps_the_link_after_its_sub_menu_when_its_text_changes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        mark(page, "nav a.inbox").await;
        mark(page, "nav a[href='/teams/acme']").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        assert_eq!(sub_menu(page).await, ["Ada", "Grace"]);
        assert_eq!(text(page, "nav a.inbox .badge").await.as_deref(), Some("2"));
        assert!(
            marked(page, "nav a.inbox").await,
            "the link after the sub-menu is the same node"
        );
        assert!(
            marked(page, "nav a[href='/teams/acme']").await,
            "the link after it is the same node"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_section_keeps_the_link_after_its_sub_menu_when_its_text_changes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        mark(page, "nav a.inbox").await;
        follow(page, "nav a[href='/second']", "Second").await;
        assert_eq!(sub_menu(page).await, Vec::<String>::new());
        assert_eq!(text(page, "nav a.inbox .badge").await.as_deref(), Some("1"));
        assert!(
            marked(page, "nav a.inbox").await,
            "the link after the sub-menu is the same node"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_documents_attributes_follow_the_new_page_except_the_clients() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        run(
            page,
            "document.documentElement.setAttribute('data-left-over', 'old'); \
             document.body.setAttribute('data-left-over', 'old')",
        )
        .await;
        follow(page, "nav a[href='/second']", "Second").await;
        let attributes: Vec<Option<String>> = page
            .eval(
                "[document.documentElement.getAttribute('data-left-over'), \
                  document.body.getAttribute('data-left-over'), \
                  document.documentElement.getAttribute('data-hydration'), \
                  document.documentElement.getAttribute('data-navigation')]",
            )
            .await
            .expect("the attributes are read");
        assert_eq!(
            attributes,
            [
                None,
                None,
                Some("complete".to_owned()),
                Some("idle".to_owned())
            ]
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_attribute_the_new_page_renders_differently_is_written() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        // The page on screen now carries another value of `lang` than the new page renders.
        run(page, "document.documentElement.setAttribute('lang', 'fr')").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let lang: Option<String> = page
            .eval("document.documentElement.getAttribute('lang')")
            .await
            .expect("the attribute is read");
        assert_eq!(lang.as_deref(), Some("en"));
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_that_is_the_same_on_both_pages_is_not_written() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        // Records every change to the page outside the detail the navigation swaps, and to the
        // attributes of `<html>` other than the client's own.
        run(
            page,
            "window.__changes = []; \
             const record = (records) => { for (const r of records) { \
               if (r.target.closest && r.target.closest('.detail')) continue; \
               if (r.target.parentElement && r.target.parentElement.closest('.detail')) continue; \
               window.__changes.push(r.type + ' ' + (r.attributeName || '') + ' ' + \
                 (r.target.nodeName || '')); } }; \
             window.__observer = new MutationObserver(record); \
             window.__observer.observe(document.body, \
               { subtree: true, childList: true, attributes: true, characterData: true }); \
             window.__root = new MutationObserver(record); \
             window.__root.observe(document.documentElement, \
               { attributes: true, attributeFilter: ['lang', 'dir', 'class', 'data-left-over'] })",
        )
        .await;
        follow(page, ".list a[href='/people/grace']", "Grace Hopper").await;
        let changes: Vec<String> = page
            .eval(
                "(() => { window.__observer.takeRecords().forEach((r) => \
                   window.__changes.push(r.type)); return window.__changes; })()",
            )
            .await
            .expect("the changes are read");
        assert_eq!(changes, Vec::<String>::new());
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_island_is_left_alone_when_items_are_added_before_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        mark(page, "nav leptos-island").await;
        follow(page, "nav a[href='/people/ada']", "Ada Lovelace").await;
        assert!(
            marked(page, "nav leptos-island").await,
            "the island is the same node"
        );
        let (hydrated, disposed): (Vec<String>, Vec<String>) = page
            .eval("[window.__standIn.hydrated, window.__standIn.disposed]")
            .await
            .expect("reads the stand-in's record");
        let shell = |names: &[String]| names.iter().filter(|name| *name == "ShellCounter").count();
        assert_eq!(shell(&hydrated), 1, "brought to life once: {hydrated:?}");
        assert_eq!(shell(&disposed), 0, "never disposed: {disposed:?}");
        assert_no_console_error(page);
    })
    .await;
}
