//! A clock a test sets by hand.

use crate::hub::DocumentClock;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// A [`DocumentClock`] that stands still until a test moves it with
/// [`advance`](Self::advance); clones are one clock. Its date and time start at the Unix
/// epoch and move with it.
#[derive(Clone, Debug)]
pub struct HandSetClock {
    now: Arc<Mutex<Instant>>,
    made: Instant,
}

impl HandSetClock {
    /// A clock that stands at the moment it was made.
    #[must_use]
    pub fn new() -> Self {
        let made = Instant::now();
        Self {
            now: Arc::new(Mutex::new(made)),
            made,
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

    fn time(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + self.now().duration_since(self.made)
    }
}

#[cfg(test)]
mod tests {
    use super::HandSetClock;
    use crate::hub::DocumentClock;
    use std::time::{Duration, SystemTime};

    #[test]
    fn the_clock_stands_still_until_it_is_moved() {
        let clock = HandSetClock::new();
        let hub_side = clock.clone();
        let start = hub_side.now();

        assert_eq!(hub_side.now(), start);
        clock.advance(Duration::from_secs(90));

        assert_eq!(hub_side.now() - start, Duration::from_secs(90));
    }

    #[test]
    fn its_date_starts_at_the_unix_epoch_and_moves_with_it() {
        let clock = HandSetClock::new();
        let at_first = clock.time();

        clock.advance(Duration::from_secs(90));

        assert_eq!(at_first, SystemTime::UNIX_EPOCH);
        assert_eq!(
            clock.time(),
            SystemTime::UNIX_EPOCH + Duration::from_secs(90)
        );
    }
}
