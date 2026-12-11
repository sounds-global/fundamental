//! [`Hold`], which keeps the answers of `/slow` back until a test lets them go.
//!
//! A test clicks the link to `/slow`, does what it means to while that answer is on its way, and
//! then asks for [`LET_GO`](crate::LET_GO) from outside the browser: every answer held is sent,
//! and every later one goes at once.
//!
//! The hold is the state the fixture serves its pages over, so each [`Fixture`](crate::Fixture)
//! has one of its own, which starts held: `/slow`'s loader waits on it through its `LoadCx`, and
//! the route at `LET_GO` lets it go through its `HttpContext`.

use std::sync::Arc;

use tokio::sync::watch;
use tracing::{error, info, instrument};

/// Whether the answers of `/slow` may go: not until a test lets them.
#[derive(Clone, Debug)]
pub(crate) struct Hold {
    gone: Arc<watch::Sender<bool>>,
}

impl Default for Hold {
    /// A hold that keeps every answer back until it is let go.
    fn default() -> Self {
        Self {
            gone: Arc::new(watch::Sender::new(false)),
        }
    }
}

impl Hold {
    /// Waits until a test has let the answers of `/slow` go.
    #[instrument(skip(self))]
    pub(crate) async fn until_let_go(&self) {
        let mut gone = self.gone.subscribe();
        if let Err(closed) = gone.wait_for(|gone| *gone).await {
            // `self` holds the sender while it waits, so this cannot happen; the answer goes.
            error!(error = %closed, "the hold on /slow ended without being let go");
        }
    }

    /// Lets every answer of `/slow` go, the ones held now and every later one.
    #[instrument(skip(self))]
    pub(crate) fn let_go(&self) {
        self.gone.send_replace(true);
        log_let_go();
    }
}

/// Says that `/slow`'s answers are let go: a helper, so the span on [`Hold::let_go`] stays
/// within clippy's complexity limit.
fn log_let_go() {
    info!("the answers of /slow are let go");
}
