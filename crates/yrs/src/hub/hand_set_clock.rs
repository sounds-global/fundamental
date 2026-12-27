//! A clock a test sets by hand.

use crate::hub::DocumentClock;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A [`DocumentClock`] that stands still until a test moves it with
/// [`advance`](Self::advance); clones are one clock.
#[derive(Clone, Debug)]
pub struct HandSetClock {
    now: Arc<Mutex<Instant>>,
}

impl HandSetClock {
    /// A clock that stands at the moment it was made.
    #[must_use]
    pub fn new() -> Self {
        Self {
            now: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Moves the clock forward by `by`.
    pub fn advance(&self, by: Duration) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) += by;
    }
}

impl Default for HandSetClock {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentClock for HandSetClock {
    fn now(&self) -> Instant {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::HandSetClock;
    use crate::hub::DocumentClock;
    use std::time::Duration;

    #[test]
    fn the_clock_stands_still_until_it_is_moved() {
        let clock = HandSetClock::new();
        let hub_side = clock.clone();
        let start = hub_side.now();

        assert_eq!(hub_side.now(), start);
        clock.advance(Duration::from_secs(90));

        assert_eq!(hub_side.now() - start, Duration::from_secs(90));
    }
}
