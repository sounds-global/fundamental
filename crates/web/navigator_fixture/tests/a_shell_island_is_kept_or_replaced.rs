//! A shell island is one unit, known by its component and its props. After a navigation one
//! whose component and props are the same is the same live instance, wherever the new page
//! renders it among its siblings; one the new page gives other props, or another component at
//! its place, is disposed and replaced by the new page's, which starts afresh.
//!
//! In the fixture's shell the people's and the teams' sections show `ShellSection`, whose props
//! name the section, and the probe `frame`, whose children name it; the links' section shows
//! the probe `links` where those show `ShellSection`. The sidebar's `ShellCounter` has no props.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser, in_the_browser_with, open,
};
use fundamental_test_browser::Page;
use tokio::time::{Instant, sleep};

/// How long a navigation has to show its page, and an island to show what it shows.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// How long a disposed island has to say something it should not.
const SETTLE: Duration = Duration::from_millis(750);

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

/// Waits until the first element `selector` matches reads `text`, failing with what it reads.
async fn shows(page: &Page, selector: &str, text: &str) {
    let read = format!(
        "document.querySelector({})?.textContent ?? null",
        literal(selector)
    );
    if let Err(error) = page
        .wait_for(&format!("{read} === {}", literal(text)), UNTIL_SHOWN)
        .await
    {
        let shown: Option<String> = page.eval(&read).await.unwrap_or_default();
        panic!("{selector} never read {text:?}, it reads {shown:?}: {error}");
    }
}

/// Clicks the element `selector` `times` times.
async fn click(page: &Page, selector: &str, times: usize) {
    for _ in 0..times {
        page.click(selector).await.expect("the element is clicked");
    }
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

/// The names the stand-in bundle brought to life and disposed, in order.
async fn stand_in_record(page: &Page) -> (Vec<String>, Vec<String>) {
    page.eval("[window.__standIn.hydrated, window.__standIn.disposed]")
        .await
        .expect("reads the stand-in's record")
}

/// How many of `names` are `name`.
fn count(names: &[String], name: &str) -> usize {
    names.iter().filter(|each| *each == name).count()
}

/// Waits until the stand-in has brought the island `name` to life `times` times.
async fn until_hydrated(page: &Page, name: &str, times: usize) {
    let script = format!(
        "window.__standIn.hydrated.filter((name) => name === {}).length === {times}",
        literal(name)
    );
    if let Err(error) = page.wait_for(&script, UNTIL_SHOWN).await {
        let (hydrated, _) = stand_in_record(page).await;
        panic!("{name} was not brought to life {times} times: {hydrated:?}: {error}");
    }
}

/// How many times the page logged exactly `line`.
fn said(page: &Page, line: &str) -> usize {
    page.console()
        .iter()
        .filter(|logged| logged.text == line)
        .count()
}

/// How many times the probe `island` read its address.
fn reads(page: &Page, island: &str) -> usize {
    let address = format!("/probe?island={island}");
    page.requests()
        .iter()
        .filter(|request| request.url.ends_with(&address))
        .count()
}

/// Waits until `holds`, failing with `what` when it does not within [`UNTIL_SHOWN`].
async fn until(page: &Page, what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + UNTIL_SHOWN;
    while !holds() {
        assert!(
            Instant::now() < deadline,
            "{what} did not happen; the console: {:?}",
            page.console()
        );
        sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_shell_island_is_neither_disposed_nor_brought_to_life_again() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        follow(page, ".list a[href='/people/grace']", "Grace Hopper").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        let (hydrated, disposed) = stand_in_record(page).await;
        for island in ["ShellCounter", "ProbeFrame"] {
            assert_eq!(count(&hydrated, island), 1, "{island}: {hydrated:?}");
            assert_eq!(count(&disposed, island), 0, "{island}: {disposed:?}");
        }
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_island_given_other_props_is_disposed_once_and_its_replacement_started_once() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        until_hydrated(page, "ShellSection", 2).await;
        sleep(SETTLE).await;
        let (hydrated, disposed) = stand_in_record(page).await;
        assert_eq!(count(&hydrated, "ShellSection"), 2, "{hydrated:?}");
        assert_eq!(count(&disposed, "ShellSection"), 1, "{disposed:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_island_of_another_component_at_its_place_is_replaced() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        follow(page, "nav a[href='/links']", "Links").await;
        until_hydrated(page, "Probe", 1).await;
        sleep(SETTLE).await;
        let (hydrated, disposed) = stand_in_record(page).await;
        assert_eq!(count(&hydrated, "ShellSection"), 1, "{hydrated:?}");
        assert_eq!(count(&disposed, "ShellSection"), 1, "{disposed:?}");
        assert_eq!(count(&hydrated, "Probe"), 1, "{hydrated:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_shell_island_carries_the_new_pages_props() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        const ISLANDS: &str = "[...document.querySelectorAll('header leptos-island')]\
             .map((island) => island.outerHTML)";
        open(page, fixture, "/people/ada").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        let navigated: Vec<String> = page.eval(ISLANDS).await.expect("the islands are read");
        open(page, fixture, "/teams/acme").await;
        let loaded: Vec<String> = page.eval(ISLANDS).await.expect("the islands are read");
        assert_eq!(navigated, loaded);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_counter_keeps_its_count_across_three_navigations() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        const COUNTER: &str = "nav leptos-island button";
        open(page, fixture, "/").await;
        click(page, COUNTER, 3).await;
        shows(page, COUNTER, "Shell clicks: 3").await;
        mark(page, "nav leptos-island").await;
        // The first adds the people's sub-menu before the counter, the last takes it away.
        for (link, heading) in [
            ("nav a[href='/people/ada']", "Ada Lovelace"),
            (".list a[href='/people/grace']", "Grace Hopper"),
            ("nav a[href='/teams/acme']", "The work of acme"),
        ] {
            follow(page, link, heading).await;
            shows(page, COUNTER, "Shell clicks: 3").await;
            assert!(
                marked(page, "nav leptos-island").await,
                "the counter is the same instance on {heading}'s page"
            );
        }
        click(page, COUNTER, 1).await;
        shows(page, COUNTER, "Shell clicks: 4").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_island_given_other_props_is_cleaned_up_and_replaced_with_fresh_state() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        const SECTION: &str = ".section-clicks";
        open(page, fixture, "/people/ada").await;
        click(page, SECTION, 2).await;
        shows(page, SECTION, "People clicks: 2").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        shows(page, SECTION, "Teams clicks: 0").await;
        until(page, "People's clean-up", || {
            said(page, "People cleaned up") == 1
        })
        .await;
        click(page, SECTION, 1).await;
        shows(page, SECTION, "Teams clicks: 1").await;
        sleep(SETTLE).await;
        assert_eq!(said(page, "People cleaned up"), 1);
        assert_eq!(said(page, "Teams cleaned up"), 0);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_shell_island_fetches_its_own_data() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        until(page, "People's first read", || reads(page, "People") == 1).await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        until(page, "Teams' first read", || reads(page, "Teams") == 1).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_island_of_another_component_at_its_place_is_cleaned_up_and_replaced() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        follow(page, "nav a[href='/links']", "Links").await;
        until(page, "People's clean-up", || {
            said(page, "People cleaned up") == 1
        })
        .await;
        until(page, "the links probe's first read", || {
            reads(page, "links") == 1
        })
        .await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kept_shell_island_keeps_its_instance_while_its_children_follow_the_page() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        const FRAME: &str = "header leptos-island:has(.probe-frame)";
        open(page, fixture, "/people/ada").await;
        until(page, "the frame's first read", || reads(page, "frame") == 1).await;
        mark(page, FRAME).await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        shows(page, ".frame-section", "Teams").await;
        assert!(marked(page, FRAME).await, "the frame is the same instance");
        sleep(SETTLE).await;
        assert_eq!(said(page, "frame cleaned up"), 0);
        assert_eq!(reads(page, "frame"), 1);
        assert_no_console_error(page);
    })
    .await;
}
