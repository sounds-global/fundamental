//! [`DocumentClock`]: where a hub reads the time.

use std::time::{Instant, SystemTime};

/// The time as a hub sees it; a test hands it a clock it sets itself, so nothing waits.
pub trait DocumentClock: Send + Sync + 'static {
    /// The time now; it never goes back.
    fn now(&self) -> Instant;

    /// The date and time now, which a hub hands to the app's projection with each update:
    /// the system's unless a clock says otherwise.
    fn time(&self) -> SystemTime {
        SystemTime::now()
    }
}
