//! After a navigation in place the reader is where a page load would have put them: at the
//! top of a new page or at the place its address names, back where they left a page they
//! return to, with focus at the page's start and its title said to a screen reader.
//!
//! Served with the real island bundle, which carries the navigator.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser_with, open,
};
use fundamental_test_browser::Page;

/// How long the page has to show what a step leads to.
const SOON: Duration = Duration::from_secs(10);

/// True while no navigation is under way.
const IDLE: &str = "document.documentElement.dataset.navigation === 'idle'";

/// How far down the long page a test scrolls before it leaves it.
const DOWN: f64 = 1500.0;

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

/// Follows the first link `selector` names, wherever the page is scrolled to.
async fn follow(page: &Page, selector: &str) {
    let followed: bool = read(
        page,
        &format!("(document.querySelector(\"{selector}\").click(), true)"),
    )
    .await;
    assert!(followed);
}

/// Opens the long page and scrolls it [`DOWN`], leaving a mark only a page load takes away.
async fn open_the_long_page_scrolled(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/long").await;
    until(page, IDLE).await;
    let scrolled: f64 = read(
        page,
        &format!("(window.__kept = true, window.scrollTo(0, {DOWN}), window.scrollY)"),
    )
    .await;
    assert!(
        (scrolled - DOWN).abs() < 1.0,
        "the long page scrolls: {scrolled}"
    );
}

/// How far down the window is scrolled.
async fn scrolled(page: &Page) -> f64 {
    read(page, "window.scrollY").await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_arrived_at_starts_at_its_top() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_long_page_scrolled(page, fixture).await;
        let _: bool = read(
            page,
            "(document.querySelector('main h1').textContent = 'Stale', true)",
        )
        .await;

        follow(page, "nav a[href='/long']").await;
        until(page, &shows("Long")).await;

        assert!(scrolled(page).await < 1.0, "the page starts at its top");
        assert!(read::<bool>(page, "window.__kept === true").await);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_names_a_place_starts_there() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;

        follow(page, "nav a[href='/long#end']").await;
        until(page, &shows("Long")).await;

        let top: f64 = read(
            page,
            "document.getElementById('end').getBoundingClientRect().top",
        )
        .await;
        assert!(top.abs() < 2.0, "the place is at the window's top: {top}");
        assert_eq!(read::<String>(page, "location.hash").await, "#end");
        assert_eq!(
            read::<String>(page, "document.activeElement.id").await,
            "end",
            "focus starts at the place"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn going_back_puts_the_reader_where_they_left_the_page() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_long_page_scrolled(page, fixture).await;

        follow(page, "nav a[href='/second']").await;
        until(page, &shows("Second")).await;
        assert!(scrolled(page).await < 1.0);

        let _: bool = read(page, "(history.back(), true)").await;
        until(page, &shows("Long")).await;
        let back = scrolled(page).await;
        assert!((back - DOWN).abs() < 1.0, "back where it was left: {back}");

        let _: bool = read(page, "(history.forward(), true)").await;
        until(page, &shows("Second")).await;
        assert!(scrolled(page).await < 1.0);

        assert!(read::<bool>(page, "window.__kept === true").await);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_in_the_page_on_screen_is_gone_back_from_without_a_fetch() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_long_page_scrolled(page, fixture).await;
        let documents = |page: &Page| {
            page.requests()
                .iter()
                .filter(|request| request.url == fixture.url("/long"))
                .count()
        };
        let before = documents(page);

        follow(page, "nav a[href='/long#end']").await;
        until(page, "location.hash === '#end'").await;
        let _: bool = read(page, "(history.back(), true)").await;
        until(page, "location.hash === ''").await;
        until(page, &format!("Math.abs(window.scrollY - {DOWN}) < 1")).await;

        assert_eq!(documents(page), before, "the page was fetched again");
        assert!(read::<bool>(page, "window.__kept === true").await);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_puts_the_reader_back_where_they_were() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_long_page_scrolled(page, fixture).await;

        page.next_load(async |page: &Page| {
            page.eval::<bool>("(location.reload(), true)")
                .await
                .map(|_| ())
        })
        .await
        .expect("the page loads again");
        until(page, IDLE).await;

        let back = scrolled(page).await;
        assert!((back - DOWN).abs() < 1.0, "back where it was: {back}");
        assert!(!read::<bool>(page, "window.__kept === true").await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_moves_to_the_new_pages_heading_and_its_title_is_announced() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        until(page, IDLE).await;
        let region = "document.getElementById('fundamental-announcer')";
        assert_eq!(
            read::<String>(page, &format!("{region}.getAttribute('aria-live')")).await,
            "polite"
        );
        assert_eq!(
            read::<String>(page, &format!("{region}.textContent")).await,
            ""
        );

        page.click("nav a[href='/second']")
            .await
            .expect("follows the link");
        until(page, &shows("Second")).await;

        assert_eq!(
            read::<String>(page, "document.activeElement.tagName").await,
            "H1"
        );
        assert_eq!(
            read::<String>(page, "document.activeElement.textContent").await,
            "Second"
        );
        assert_eq!(
            read::<String>(page, &format!("{region}.textContent")).await,
            "Second"
        );
        let size: f64 = read(page, &format!("{region}.getBoundingClientRect().width")).await;
        assert!(size <= 1.0, "the announcement is off screen: {size}");
        assert_no_console_error(page);
    })
    .await;
}
