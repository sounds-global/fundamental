//! [`ConflictRetry`]: how often a conflicting transaction is run again.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How [`TypeqlPool::transaction`](crate::TypeqlPool::transaction) runs a transaction again
/// after an isolation conflict.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictRetry {
    /// How many times a conflicting transaction is run again, after its first run.
    pub max_retries: u32,
    /// The wait before the first rerun; each later one doubles it.
    pub base_delay: Duration,
    /// The longest wait between two runs.
    pub max_delay: Duration,
    /// How far a wait is randomised, from `0.0` (not at all) to `1.0`, so transactions that
    /// conflicted once do not meet again.
    pub jitter_factor: f64,
}

impl Default for ConflictRetry {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay: Duration::from_millis(10),
            max_delay: Duration::from_secs(1),
            jitter_factor: 0.25,
        }
    }
}

impl ConflictRetry {
    /// The default policy: three reruns, from 10 ms, a quarter of each wait randomised.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A policy that never runs a transaction again.
    #[must_use]
    pub fn never() -> Self {
        Self::default().max_retries(0)
    }

    /// Sets how many times a conflicting transaction is run again.
    #[must_use]
    pub const fn max_retries(mut self, max: u32) -> Self {
        self.max_retries = max;
        self
    }

    /// Sets the wait before the first rerun.
    #[must_use]
    pub const fn base_delay(mut self, delay: Duration) -> Self {
        self.base_delay = delay;
        self
    }

    /// Sets the longest wait between two runs.
    #[must_use]
    pub const fn max_delay(mut self, delay: Duration) -> Self {
        self.max_delay = delay;
        self
    }

    /// Sets how far a wait is randomised, clamped to `0.0..=1.0`.
    #[must_use]
    pub const fn jitter_factor(mut self, factor: f64) -> Self {
        self.jitter_factor = factor.clamp(0.0, 1.0);
        self
    }

    /// The wait before rerun number `attempt`, counted from one: the base delay doubled per
    /// earlier rerun, randomised by the jitter factor and capped at the longest wait.
    #[must_use]
    pub fn delay(&self, attempt: u32) -> Duration {
        let base = millis(self.base_delay);
        let exponent = attempt.saturating_sub(1).min(10);
        let delay = base.saturating_mul(1_u64 << exponent);
        let spread = spread_of(delay, self.jitter_factor);
        let jittered = if spread == 0 {
            delay
        } else {
            // In `delay - spread ..= delay + spread`.
            delay.saturating_sub(spread) + entropy() % (spread * 2 + 1)
        };
        Duration::from_millis(jittered.min(millis(self.max_delay)))
    }
}

/// `duration` in whole milliseconds, saturating.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// How many milliseconds either side of `delay` a wait may land.
fn spread_of(delay: u64, factor: f64) -> u64 {
    let thousandths = (factor.clamp(0.0, 1.0) * 1000.0).round();
    // In `0..=1000` after the clamp, so the cast neither truncates nor loses a sign.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=1000"
    )]
    let thousandths = thousandths as u64;
    delay.saturating_mul(thousandths) / 1000
}

/// A number that differs between two calls: the clock's nanoseconds, mixed.
fn entropy() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    u64::from(nanos).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady() -> ConflictRetry {
        ConflictRetry::new()
            .base_delay(Duration::from_millis(100))
            .max_delay(Duration::from_secs(10))
            .jitter_factor(0.0)
    }

    #[test]
    fn each_rerun_waits_twice_as_long() {
        assert_eq!(steady().delay(1), Duration::from_millis(100));
        assert_eq!(steady().delay(2), Duration::from_millis(200));
        assert_eq!(steady().delay(3), Duration::from_millis(400));
    }

    #[test]
    fn a_wait_is_capped_at_the_longest() {
        let capped = steady().max_delay(Duration::from_millis(500));
        assert_eq!(capped.delay(10), Duration::from_millis(500));
        assert_eq!(capped.delay(u32::MAX), Duration::from_millis(500));
    }

    #[test]
    fn jitter_keeps_a_wait_within_its_spread() {
        let jittered = steady().jitter_factor(0.25);
        for _ in 0..50 {
            let delay = jittered.delay(1);
            assert!(delay >= Duration::from_millis(75), "{delay:?}");
            assert!(delay <= Duration::from_millis(125), "{delay:?}");
        }
    }

    #[test]
    fn a_jitter_factor_out_of_range_is_clamped() {
        assert!((steady().jitter_factor(7.0).jitter_factor - 1.0).abs() < f64::EPSILON);
        assert!(steady().jitter_factor(-1.0).jitter_factor.abs() < f64::EPSILON);
    }

    #[test]
    fn never_means_no_rerun() {
        assert_eq!(ConflictRetry::never().max_retries, 0);
    }
}
