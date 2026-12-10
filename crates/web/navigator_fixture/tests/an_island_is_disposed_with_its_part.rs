//! Real islands, hydrated from wasm, disposed with the part of the page that holds them: their
//! clean-up runs once, their effects and queries stop, and every island outside goes on.
//!
//! The page at `/disposal` holds the probe `outer` in `#part`, with the probe `inner` in its
//! children, a part `#empty` with no island, controls before both and the probe `after` after
//! them. Each probe says in the console what it runs, and reads `/probe?island=<name>` again
//! after each write.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, Islands, in_the_browser_with};
use fundamental_test_browser::Page;
use tokio::time::{Instant, sleep};

const HYDRATED: &str = "document.documentElement.dataset.hydration === 'complete'";

/// How long a reactive change has to show what it does, or that it does nothing.
const SETTLE: Duration = Duration::from_millis(750);

/// How long to wait for something the page is about to say or do.
const SOON: Duration = Duration::from_secs(5);

/// The probes of `#part`, the outer one holding the inner one.
const PROBES: [&str; 2] = ["outer", "inner"];

/// The probe outside `#part`, which the walk reaches after `outer`'s children.
const OUTSIDE: &str = "after";

/// Opens the disposal page and waits until its islands are live and their queries have read
/// once.
async fn open(page: &Page, fixture: &Fixture) {
    page.goto(&fixture.url("/disposal"))
        .await
        .expect("the disposal page loads");
    page.wait_for(HYDRATED, Duration::from_secs(15))
        .await
        .expect("hydration completes");
    for probe in PROBES.into_iter().chain([OUTSIDE]) {
        until_read(page, probe, 1).await;
    }
}

/// Disposes the islands within the element `selector` names, through the page's dispose entry.
async fn dispose(page: &Page, selector: &str) {
    let disposed: bool = page
        .eval(&format!(
            "(window.__disposeWithin(document.querySelector('{selector}')), true)"
        ))
        .await
        .expect("the page offers its dispose entry");
    assert!(disposed);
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

/// Asserts the page wrote no error to its console and threw nothing.
fn no_console_error(page: &Page) {
    let console = page.console();
    assert!(
        console
            .iter()
            .all(|line| line.level != "error" && line.level != "exception"),
        "{console:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_islands_clean_up_runs_once_when_its_part_is_disposed() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture).await;
        for probe in PROBES {
            assert_eq!(said(page, &format!("{probe} cleaned up")), 0);
        }

        dispose(page, "#part").await;
        for probe in PROBES {
            until_said(page, &format!("{probe} cleaned up"), 1).await;
        }
        sleep(SETTLE).await;

        for probe in PROBES {
            assert_eq!(said(page, &format!("{probe} cleaned up")), 1, "{probe}");
        }
        no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disposed_islands_effect_no_longer_runs_when_its_signal_changes() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture).await;
        page.click("button.tick").await.expect("ticks");
        for probe in PROBES {
            until_said(page, &format!("{probe} saw tick 1"), 1).await;
        }

        dispose(page, "#part").await;
        page.click("button.tick").await.expect("ticks again");
        until_said(page, "controls saw tick 2", 1).await;
        sleep(SETTLE).await;

        for probe in PROBES {
            assert_eq!(said(page, &format!("{probe} saw tick 2")), 0, "{probe}");
        }
        no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disposed_islands_query_makes_no_request_after_a_write() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture).await;
        page.click("button.save").await.expect("saves");
        for probe in PROBES {
            until_read(page, probe, 2).await;
        }

        dispose(page, "#part").await;
        page.click("button.save").await.expect("saves again");
        sleep(SETTLE).await;

        for probe in PROBES {
            assert_eq!(reads(page, probe), 2, "{probe}");
        }
        no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn islands_outside_a_disposed_part_still_work() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture).await;
        dispose(page, "#part").await;

        page.click("nav button")
            .await
            .expect("clicks the shell's counter");
        page.wait_for(
            "document.querySelector('nav button').textContent === 'Shell clicks: 1'",
            SOON,
        )
        .await
        .expect("the shell's counter counts the click");
        page.click("button.tick").await.expect("ticks");
        until_said(page, "controls saw tick 1", 1).await;
        until_said(page, &format!("{OUTSIDE} saw tick 1"), 1).await;
        page.click("button.save").await.expect("saves");
        until_read(page, OUTSIDE, 2).await;

        assert_eq!(said(page, &format!("{OUTSIDE} cleaned up")), 0);
        no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disposing_a_part_again_or_a_part_without_islands_does_nothing() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture).await;
        dispose(page, "#part").await;
        for probe in PROBES {
            until_said(page, &format!("{probe} cleaned up"), 1).await;
        }
        let before = page.console().len();

        dispose(page, "#part").await;
        dispose(page, "#empty").await;
        sleep(SETTLE).await;

        assert_eq!(page.console()[before..], [], "nothing more is said");
        no_console_error(page);
    })
    .await;
}
