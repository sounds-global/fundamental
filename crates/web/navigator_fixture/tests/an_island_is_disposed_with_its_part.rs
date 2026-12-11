//! Real islands, hydrated from wasm, disposed with the part of the page that holds them: their
//! clean-up runs once, their effects and queries stop, and every island outside goes on.
//!
//! The page at `/disposal` holds the probe `outer` in `#part`, with the probe `inner` in its
//! children, a part `#empty` with no island, controls before both and the probe `after` after
//! them. Each probe says in the console what it runs, and reads `/probe?island=<name>` again
//! after each write.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser_with, open, reads, said, until_read,
    until_said,
};
use fundamental_test_browser::Page;
use tokio::time::sleep;

/// How long a reactive change has to show what it does, or that it does nothing.
const SETTLE: Duration = Duration::from_millis(750);

/// How long the shell's counter has to count a click.
const SOON: Duration = Duration::from_secs(5);

/// The probes of `#part`, the outer one holding the inner one.
const PROBES: [&str; 2] = ["outer", "inner"];

/// The probe outside `#part`, which the walk reaches after `outer`'s children.
const OUTSIDE: &str = "after";

/// Opens the disposal page and waits until its islands are live and their queries have read
/// once.
async fn open_the_disposal_page(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/disposal").await;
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

#[tokio::test(flavor = "multi_thread")]
async fn an_islands_clean_up_runs_once_when_its_part_is_disposed() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_disposal_page(page, fixture).await;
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
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disposed_islands_effect_no_longer_runs_when_its_signal_changes() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_disposal_page(page, fixture).await;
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
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disposed_islands_query_makes_no_request_after_a_write() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_disposal_page(page, fixture).await;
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
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn islands_outside_a_disposed_part_still_work() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_disposal_page(page, fixture).await;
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
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disposing_a_part_again_or_a_part_without_islands_does_nothing() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open_the_disposal_page(page, fixture).await;
        dispose(page, "#part").await;
        for probe in PROBES {
            until_said(page, &format!("{probe} cleaned up"), 1).await;
        }
        let before = page.console().len();

        dispose(page, "#part").await;
        dispose(page, "#empty").await;
        sleep(SETTLE).await;

        assert_eq!(page.console()[before..], [], "nothing more is said");
        assert_no_console_error(page);
    })
    .await;
}
