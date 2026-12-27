//! [`DocumentClock`]: where a hub reads the time.

use std::time::Instant;

/// The time as a hub sees it; a test hands it a clock it sets itself, so nothing waits.
pub trait DocumentClock: Send + Sync + 'static {
    /// The time now; it never goes back.
    fn now(&self) -> Instant;
}
