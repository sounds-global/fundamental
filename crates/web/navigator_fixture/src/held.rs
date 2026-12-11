//! The answer of `/slow`, which the server holds back until a test lets it go.
//!
//! A test clicks the link to `/slow`, does what it means to while that answer is on its way, and
//! then asks for [`LET_GO`] from outside the browser: every answer held is sent, and every later
//! one goes at once.
//!
//! The hold is the test process's, not one fixture's: a page cannot reach the fixture that
//! serves it. Every browser test runs in a process of its own (nextest's), so each starts held.

use std::sync::LazyLock;

use tokio::sync::watch;
use tracing::{error, info, instrument};

/// The address a test asks, with a plain `GET`, to let `/slow`'s answers go.
pub const LET_GO: &str = "/slow/go";

/// Whether `/slow`'s answers may go: not until a test lets them.
static LET_GONE: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(false));

/// Waits until a test has let `/slow`'s answers go.
#[instrument]
pub(crate) async fn until_let_go() {
    let mut gone = LET_GONE.subscribe();
    if let Err(closed) = gone.wait_for(|gone| *gone).await {
        // The sender is a static and is never dropped, so this cannot happen; the answer goes.
        error!(error = %closed, "the hold on /slow ended without being let go");
    }
}

/// Lets every answer of `/slow` go, the ones held now and every later one.
#[instrument]
pub(crate) fn let_go() {
    LET_GONE.send_replace(true);
    log_let_go();
}

/// Says that `/slow`'s answers are let go: a helper, so the span on [`let_go`] stays within
/// clippy's complexity limit.
fn log_let_go() {
    info!("the answers of /slow are let go");
}
