//! The bounded harness a browser test drives the fixture in.

use std::any::Any;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::Duration;

use fundamental_test_browser::{Browser, Page};
use futures::FutureExt;
use tokio::time::timeout;
use tracing::{error, instrument, warn};

use crate::fixture::{Fixture, Served};
use crate::islands::Islands;

/// How long one browser test may take, from its first step to its last.
pub const BUDGET: Duration = Duration::from_secs(60);

/// Runs `test` against a fresh fixture served with the stand-in bundle, in a page of its own,
/// within [`BUDGET`].
///
/// The page's browser context and the fixture's server end whether `test` passes, fails or
/// runs out of time; then its failure, or the timeout, is raised.
///
/// # Panics
/// When the browser cannot be reached, when `test` panics, and when it overruns [`BUDGET`].
pub async fn in_the_browser(test: impl AsyncFnOnce(&Page, &Fixture)) {
    in_the_browser_with(Islands::StandIn, test).await;
}

/// Runs `test` as [`in_the_browser`] does, against a fixture served with `islands`.
///
/// The real bundle is built before the browser is reached and before [`BUDGET`] starts, so its
/// build never counts against the test, and a missing piece of the toolchain fails the test by
/// name rather than by a timeout.
///
/// # Panics
/// When the real bundle cannot be built, when the browser cannot be reached, when `test`
/// panics, and when it overruns [`BUDGET`].
pub async fn in_the_browser_with(islands: Islands, test: impl AsyncFnOnce(&Page, &Fixture)) {
    run(islands, Served::OutsideDevelopment, test).await;
}

/// Runs `test` as [`in_the_browser`] does, against a fixture served with the stand-in bundle as
/// an app in development is served: its files read from disk and the development live reload
/// mounted, so every page knows it is in development.
///
/// # Panics
/// As [`in_the_browser`].
pub async fn in_development(test: impl AsyncFnOnce(&Page, &Fixture)) {
    run(Islands::StandIn, Served::InDevelopment, test).await;
}

/// Runs `test` against a fixture served with `islands`, in development or outside it as
/// `served` says, within [`BUDGET`], and ends its page and its server however it ends.
#[instrument(skip(test), fields(budget = ?BUDGET))]
async fn run(islands: Islands, served: Served, test: impl AsyncFnOnce(&Page, &Fixture)) {
    let bundle = islands.ready().await;
    let browser = Browser::connect().await.expect("the test browser");
    let page = browser.page().await.expect("a page of its own");
    let fixture = match Fixture::serve(bundle, served).await {
        Ok(fixture) => fixture,
        Err(error) => {
            if let Err(closing) = page.close().await {
                warn!(error = %closing, "the page's browser context did not close");
            }
            panic!("the fixture app is not served: {error}");
        }
    };
    let ending = bounded(BUDGET, test(&page, &fixture)).await;
    let closed = page.close().await;
    fixture.stop().await;
    if let Err(error) = &closed {
        warn!(%error, "the page's browser context did not close");
    }
    raise(ending);
    closed.expect("the page's browser context closes");
}

/// How a test that did not pass ended.
enum Ending {
    /// It panicked, with this payload.
    Failed(Box<dyn Any + Send>),
    /// It was still running when this budget ran out.
    Overran(Duration),
}

/// Runs `test` within `budget` and answers how it ended, so what follows it always runs.
async fn bounded(budget: Duration, test: impl Future<Output = ()>) -> Result<(), Ending> {
    match timeout(budget, AssertUnwindSafe(test).catch_unwind()).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(failure)) => Err(Ending::Failed(failure)),
        Err(_elapsed) => {
            error!(?budget, "the test did not finish within its budget");
            Err(Ending::Overran(budget))
        }
    }
}

/// Raises how a test ended: its own failure again, or the timeout.
///
/// # Panics
/// When the test failed or overran.
fn raise(ending: Result<(), Ending>) {
    match ending {
        Ok(()) => {}
        Err(Ending::Failed(failure)) => resume_unwind(failure),
        Err(Ending::Overran(budget)) => panic!("the test did not finish within {budget:?}"),
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::time::Duration;

    use super::{Ending, bounded, raise};

    const PLENTY: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn a_test_that_passes_ends_well() {
        assert!(bounded(PLENTY, async {}).await.is_ok());
    }

    #[tokio::test]
    async fn a_test_that_panics_is_caught_so_the_page_and_server_still_end() {
        let ending = bounded(PLENTY, async { panic!("the test's own failure") }).await;
        let Err(Ending::Failed(failure)) = ending else {
            panic!("the panic is caught as the test's failure");
        };
        assert_eq!(
            failure.downcast_ref::<&str>(),
            Some(&"the test's own failure")
        );
    }

    #[tokio::test]
    async fn a_test_past_its_budget_is_stopped_so_the_page_and_server_still_end() {
        let budget = Duration::from_millis(10);
        let ending = bounded(budget, pending::<()>()).await;
        assert!(matches!(ending, Err(Ending::Overran(overran)) if overran == budget));
    }

    #[test]
    #[should_panic(expected = "the test's own failure")]
    fn a_caught_failure_is_raised_again() {
        raise(Err(Ending::Failed(Box::new("the test's own failure"))));
    }

    #[test]
    #[should_panic(expected = "the test did not finish within 10ms")]
    fn an_overrun_is_raised_as_a_timeout() {
        raise(Err(Ending::Overran(Duration::from_millis(10))));
    }
}
