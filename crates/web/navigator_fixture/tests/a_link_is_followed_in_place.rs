//! The fixture navigates in place: a followed link swaps the part of the page that differs,
//! the shell stays as it is, and the browser's history and the page's head follow.
//!
//! Served with the real island bundle: the navigator is part of it, turned on by the bundle's
//! hydration set-up as an app turns it on.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser_with, open,
};
use fundamental_test_browser::Page;
use tokio::time::{Instant, sleep};

/// How long the page has to show what a step leads to.
const SOON: Duration = Duration::from_secs(10);

/// True while no navigation is under way.
const IDLE: &str = "document.documentElement.dataset.navigation === 'idle'";

/// True once the page whose heading is `heading` is on screen and the navigation to it over.
fn shows(heading: &str) -> String {
    format!("document.querySelector('main h1')?.textContent === '{heading}' && {IDLE}")
}

/// Waits until `condition` holds, failing with what the console holds when it never does.
async fn until(page: &Page, condition: &str) {
    if let Err(error) = page.wait_for(condition, SOON).await {
        panic!(
            "`{condition}` never held: {error}; the console: {:?}",
            page.console()
        );
    }
}

/// Reads `expression` in the page.
async fn read<T: serde::de::DeserializeOwned>(page: &Page, expression: &str) -> T {
    page.eval(expression)
        .await
        .unwrap_or_else(|error| panic!("`{expression}` is not read: {error}"))
}

/// Leaves a mark on the window and remembers the shell's element, both of which only a page
/// load takes away.
async fn mark(page: &Page) {
    let marked: bool = read(
        page,
        "(window.__kept = true, window.__shell = document.querySelector('nav'), true)",
    )
    .await;
    assert!(marked);
}

/// Whether the window still carries the mark, and the shell is still the element it was.
async fn kept(page: &Page) -> bool {
    read(
        page,
        "window.__kept === true && window.__shell === document.querySelector('nav')",
    )
    .await
}

/// Clicks the first element `selector` names.
async fn click(page: &Page, selector: &str) {
    page.click(selector)
        .await
        .unwrap_or_else(|error| panic!("`{selector}` is not clicked: {error}"));
}

/// Clicks `selector` and waits for the page load it leads to.
async fn click_and_load(page: &Page, selector: &str) {
    page.next_load(async |page: &Page| page.click(selector).await)
        .await
        .unwrap_or_else(|error| panic!("`{selector}` led to no page load: {error}"));
}

/// Waits until the page has logged exactly `line`.
async fn until_said(page: &Page, line: &str) {
    let deadline = Instant::now() + SOON;
    while !page.console().iter().any(|logged| logged.text == line) {
        assert!(
            Instant::now() < deadline,
            "`{line}` was never logged; the console: {:?}",
            page.console()
        );
        sleep(Duration::from_millis(50)).await;
    }
}

/// How many documents the page asked the fixture for at `path`, by any means.
fn asked_for(page: &Page, fixture: &Fixture, path: &str) -> usize {
    let url = fixture.url(path);
    page.requests()
        .iter()
        .filter(|request| request.url == url)
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_page_is_hydrated_and_its_navigation_idle() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_followed_link_swaps_the_page_and_keeps_the_shell_as_it_is() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        click(page, "nav button").await;
        until(
            page,
            "document.querySelector('nav button').textContent === 'Shell clicks: 1'",
        )
        .await;
        mark(page).await;

        click(page, "nav a[href='/second']").await;
        until(page, &shows("Second")).await;

        assert!(
            kept(page).await,
            "the page was loaded, or its shell replaced"
        );
        let counter: String = read(page, "document.querySelector('nav button').textContent").await;
        assert_eq!(
            counter, "Shell clicks: 1",
            "the shell's island kept its state"
        );
        click(page, "nav button").await;
        until(
            page,
            "document.querySelector('nav button').textContent === 'Shell clicks: 2'",
        )
        .await;
        assert_eq!(asked_for(page, fixture, "/second"), 1);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_address_the_title_and_the_head_follow_the_page() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        let description = "document.querySelector('meta[name=description]')?.content ?? null";
        assert_eq!(read::<String>(page, "document.title").await, "Home");
        assert_eq!(read::<Option<String>>(page, description).await, None);
        let styles: u32 = read(page, "document.head.children.length").await;

        click(page, "nav a[href='/second']").await;
        until(page, &shows("Second")).await;

        assert_eq!(read::<String>(page, "location.pathname").await, "/second");
        assert_eq!(read::<String>(page, "document.title").await, "Second");
        assert_eq!(
            read::<Option<String>>(page, description).await.as_deref(),
            Some("The second page of the fixture.")
        );
        assert_eq!(
            read::<u32>(page, "document.head.children.length").await,
            styles + 1,
            "only the description was added to the head"
        );
        assert_eq!(
            read::<u32>(page, "document.querySelectorAll('title').length").await,
            1
        );

        click(page, "nav a[href='/']").await;
        until(page, &shows("Home")).await;
        assert_eq!(read::<String>(page, "document.title").await, "Home");
        assert_eq!(read::<Option<String>>(page, description).await, None);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_islands_of_the_page_left_are_disposed_and_the_new_pages_come_to_life() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/disposal").await;
        until(page, IDLE).await;
        mark(page).await;

        click(page, "nav a[href='/']").await;
        until(page, &shows("Home")).await;

        for probe in ["outer", "inner", "after"] {
            until_said(page, &format!("{probe} cleaned up")).await;
        }
        click(page, "main button").await;
        until(
            page,
            "document.querySelector('main button').textContent === 'Page clicks: 1'",
        )
        .await;
        assert!(kept(page).await);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_of_the_page_arrived_at_loads_its_own_data() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;

        click(page, "nav a[href='/records/ada']").await;
        until(page, &shows("A record")).await;

        until(
            page,
            "document.querySelector('.record-name')?.textContent === 'Ada Lovelace'",
        )
        .await;
        assert_eq!(asked_for(page, fixture, "/names/ada"), 1);
        assert!(kept(page).await);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn going_back_and_forward_swaps_the_page_again() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;
        click(page, "nav a[href='/second']").await;
        until(page, &shows("Second")).await;

        let _: bool = read(page, "(history.back(), true)").await;
        until(page, &shows("Home")).await;
        assert_eq!(read::<String>(page, "location.pathname").await, "/");
        assert_eq!(read::<String>(page, "document.title").await, "Home");
        click(page, "main button").await;
        until(
            page,
            "document.querySelector('main button').textContent === 'Page clicks: 1'",
        )
        .await;

        let _: bool = read(page, "(history.forward(), true)").await;
        until(page, &shows("Second")).await;
        assert_eq!(read::<String>(page, "location.pathname").await, "/second");

        assert!(kept(page).await, "a traversal loaded the page");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_with_no_page_shows_the_not_found_page_in_place() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;

        click(page, "nav a[href='/nowhere']").await;
        until(page, &shows("No such page")).await;

        assert_eq!(read::<String>(page, "location.pathname").await, "/nowhere");
        assert_eq!(read::<String>(page, "document.title").await, "Not found");
        assert!(kept(page).await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_from_another_build_is_loaded_whole() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;

        click_and_load(page, "nav a[href='/other-build']").await;

        until(
            page,
            "document.querySelector('h1')?.textContent === 'Another build'",
        )
        .await;
        assert_eq!(
            read::<String>(page, "location.pathname").await,
            "/other-build"
        );
        assert!(!kept(page).await, "another build's page was swapped in");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_is_no_page_is_loaded_by_the_browser() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;

        click_and_load(page, "nav a[href='/probe']").await;

        assert_eq!(read::<String>(page, "location.pathname").await, "/probe");
        assert_eq!(
            read::<String>(page, "document.body.textContent").await,
            "read"
        );
        assert!(!kept(page).await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_asks_for_a_page_load_gets_one() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        mark(page).await;

        click_and_load(page, "nav a[data-navigation='reload']").await;

        until(page, &shows("Second")).await;
        assert!(!kept(page).await, "the link was followed in place");
    })
    .await;
}
