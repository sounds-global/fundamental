//! A swap disposes the islands that leave the page and brings to life the islands that arrive:
//! the leaving ones before their nodes are removed, the arriving ones once their nodes are in
//! the page, parents before their children. The shell's islands stay as they are.
//!
//! Most tests read the stand-in bundle's record of what it was asked, in `window.__standIn.steps`;
//! the ones on the real bundle see the islands' clean-up, queries and data.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser, in_the_browser_with, open,
};
use fundamental_test_browser::Page;
use tokio::time::{Instant, sleep};

/// How long a navigation has to show its page, and its islands to come to life.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// How long a reactive change has to show what it does, or that it does nothing.
const SETTLE: Duration = Duration::from_millis(750);

/// How long to wait for something the page is about to say or do.
const SOON: Duration = Duration::from_secs(5);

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

/// What the stand-in recorded so far, in order.
async fn steps(page: &Page) -> Vec<String> {
    page.eval("window.__standIn.steps")
        .await
        .expect("reads the stand-in's record")
}

/// Waits until the stand-in has recorded `count` steps, and answers them.
async fn until_steps(page: &Page, count: usize) -> Vec<String> {
    if let Err(error) = page
        .wait_for(
            &format!("window.__standIn.steps.length >= {count}"),
            UNTIL_SHOWN,
        )
        .await
    {
        panic!(
            "{count} steps were not recorded: {error}; recorded: {:?}; console: {:?}",
            steps(page).await,
            page.console()
        );
    }
    steps(page).await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_islands_that_leave_are_disposed_while_their_nodes_are_in_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/disposal").await;
        let before = steps(page).await.len();
        follow(page, "nav a[href='/second']", "Second").await;
        let recorded = until_steps(page, before + 4).await;
        assert_eq!(
            recorded[before..],
            [
                "disposed Controls",
                "disposed Probe (nested)",
                "disposed ProbeFrame",
                "disposed Probe",
            ]
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_islands_that_arrive_come_to_life_in_the_page_parents_first() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/second").await;
        let before = steps(page).await.len();
        follow(page, "nav a[href='/disposal']", "Disposal").await;
        let recorded = until_steps(page, before + 4).await;
        assert_eq!(
            recorded[before..],
            [
                "hydrated Controls",
                "hydrated ProbeFrame",
                "hydrated Probe (nested)",
                "hydrated Probe",
            ]
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shells_island_is_neither_disposed_nor_brought_to_life_again() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = steps(page).await.len();
        follow(page, "nav a[href='/disposal']", "Disposal").await;
        until_steps(page, before + 1 + 4).await;
        follow(page, "nav a[href='/']", "Home").await;
        let recorded = until_steps(page, before + 1 + 4 + 4 + 1).await;
        let shell: Vec<&String> = recorded[before..]
            .iter()
            .filter(|step| step.contains("ShellCounter"))
            .collect();
        assert_eq!(shell, Vec::<&String>::new(), "{recorded:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_that_fails_to_start_is_reported_and_the_others_still_start() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/records/ada").await;
        let before = steps(page).await.len();
        follow(
            page,
            ".records a[href='/records/failing']",
            "A record, failed on its way to life",
        )
        .await;
        let recorded = until_steps(page, before + 4).await;
        assert_eq!(
            recorded[before..],
            [
                "disposed RecordName",
                "hydrated RecordName",
                "hydrated FailingIsland",
                "hydrated RecordName",
            ]
        );
        let path: String = page.eval("location.pathname").await.expect("the address");
        assert_eq!(path, "/records/failing");
        let console = page.console();
        let errors: Vec<_> = console
            .iter()
            .filter(|line| line.level == "error" || line.level == "exception")
            .collect();
        assert_eq!(errors.len(), 1, "{console:?}");
        assert!(errors[0].text.contains("FailingIsland"), "{console:?}");
    })
    .await;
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

/// Waits until `holds`, failing with `what` when it does not within [`SOON`].
async fn until(page: &Page, what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + SOON;
    while !holds() {
        assert!(
            Instant::now() < deadline,
            "{what} did not happen; the console: {:?}",
            page.console()
        );
        sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until the page has logged `line` exactly `times` times.
async fn until_said(page: &Page, line: &str, times: usize) {
    let what = format!("`{line}` logged {times} times");
    until(page, &what, || said(page, line) == times).await;
}

/// Waits until the probe `island` has read its address exactly `times` times.
async fn until_read(page: &Page, island: &str, times: usize) {
    let what = format!("{island} read {times} times");
    until(page, &what, || reads(page, island) == times).await;
}

/// The probes of the disposal page, which leave it with a navigation to `/saving`.
const LEAVING: [&str; 3] = ["outer", "inner", "after"];

/// Opens the disposal page, waits until its probes have read once, and follows its link to
/// `/saving`, whose probe `arrived` has read once by the time this ends.
async fn leave_the_disposal_page(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/disposal").await;
    for probe in LEAVING {
        until_read(page, probe, 1).await;
    }
    follow(page, "a.onward", "Saving").await;
    until_read(page, "arrived", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_navigation_runs_the_clean_up_of_the_islands_it_removes() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        leave_the_disposal_page(page, fixture).await;
        for probe in LEAVING {
            until_said(page, &format!("{probe} cleaned up"), 1).await;
        }
        sleep(SETTLE).await;

        for probe in LEAVING {
            assert_eq!(said(page, &format!("{probe} cleaned up")), 1, "{probe}");
        }
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_islands_query_makes_no_request_after_a_write() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        leave_the_disposal_page(page, fixture).await;
        page.click("button.save").await.expect("saves");
        until_read(page, "arrived", 2).await;
        sleep(SETTLE).await;

        for probe in LEAVING {
            assert_eq!(reads(page, probe), 1, "{probe}");
        }
        assert_no_console_error(page);
    })
    .await;
}

/// Where the `RecordName` island shows its name.
const SHOWN: &str = "document.querySelector('.record-name')?.textContent";

/// Waits until the `RecordName` island shows `name`.
async fn shows(page: &Page, name: &str) {
    if let Err(error) = page
        .wait_for(&format!("{SHOWN} === {}", literal(name)), UNTIL_SHOWN)
        .await
    {
        let shown: Option<String> = page.eval(SHOWN).await.unwrap_or_default();
        panic!("the island never showed {name}, it shows {shown:?}: {error}");
    }
}

/// The requests the page made for a record's name, by path.
fn name_requests(page: &Page) -> Vec<String> {
    page.requests()
        .into_iter()
        .filter_map(|request| {
            request
                .url
                .split_once("/names/")
                .map(|(_, record)| format!("/names/{record}"))
        })
        .collect()
}

/// Keeps every name a `RecordName` island shows from now on, in order, in `window.__shown`.
const KEEP_WHAT_IS_SHOWN: &str = "(() => {
    window.__shown = [];
    const main = document.querySelector('main');
    new MutationObserver(() => {
        for (const name of main.querySelectorAll('.record-name')) {
            window.__shown.push(name.textContent);
        }
    }).observe(main, { subtree: true, childList: true, characterData: true });
    return true;
})()";

#[tokio::test(flavor = "multi_thread")]
async fn an_island_that_arrives_by_navigation_requests_its_own_record_and_shows_it() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/records/ada").await;
        shows(page, "Ada Lovelace").await;
        let kept: bool = page
            .eval(KEEP_WHAT_IS_SHOWN)
            .await
            .expect("what is shown is kept");
        assert!(kept);

        page.click(".records a[href='/records/grace']")
            .await
            .expect("the link is clicked");
        shows(page, "Grace Hopper").await;

        let path: String = page.eval("location.pathname").await.expect("the address");
        assert_eq!(path, "/records/grace");
        assert_eq!(name_requests(page), ["/names/grace"]);
        let shown: Vec<String> = page
            .eval("window.__shown")
            .await
            .expect("reads what the island showed");
        assert!(
            !shown.iter().any(|name| name == "Ada Lovelace"),
            "the arriving island showed the first page's record: {shown:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}
