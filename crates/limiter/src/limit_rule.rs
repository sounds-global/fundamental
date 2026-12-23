use std::time::Duration;

use tracing::{error, instrument};

use crate::LimiterError;

/// How many times in how long a window one kind of subject may do something.
///
/// The name is part of every counter: two rules need two names, and renaming one starts it afresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitRule {
    name: &'static str,
    highest: u64,
    window_secs: u32,
}

impl LimitRule {
    /// The rule `name`, allowing `highest` calls in each `window`.
    ///
    /// # Errors
    ///
    /// [`LimiterError::InvalidRule`] when `name` is empty, `highest` is zero, or `window` is not a
    /// whole number of seconds from 1 to [`u32::MAX`].
    #[instrument(name = "fundamental.limiter.rule")]
    pub fn new(name: &'static str, highest: u64, window: Duration) -> Result<Self, LimiterError> {
        Self::checked(name, highest, window).inspect_err(log_refusal)
    }

    fn checked(name: &'static str, highest: u64, window: Duration) -> Result<Self, LimiterError> {
        let refused = |problem| Err(LimiterError::InvalidRule { name, problem });
        if name.is_empty() {
            return refused("the name is empty");
        }
        if highest == 0 {
            return refused("a highest count of zero would refuse every call");
        }
        match u32::try_from(window.as_secs()) {
            Ok(window_secs) if window_secs > 0 && window.subsec_nanos() == 0 => Ok(Self {
                name,
                highest,
                window_secs,
            }),
            _ => refused("the window is not a whole number of seconds from 1 to 4294967295"),
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    pub(crate) fn highest(&self) -> u64 {
        self.highest
    }

    /// The first second after the window that holds `now`, both since the Unix epoch.
    pub(crate) fn window_ends_at(&self, now: i64) -> i64 {
        let window = i64::from(self.window_secs);
        now - now.rem_euclid(window) + window
    }
}

/// Logs what `#[instrument(err(Debug))]` would, whose expansion passes the complexity limit.
fn log_refusal(refusal: &LimiterError) {
    error!(error = ?refusal);
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use tracing_test::traced_test;

    use super::*;

    #[test]
    fn a_rule_that_could_never_work_is_refused() {
        let second = Duration::from_secs(1);
        for (name, highest, window) in [
            ("", 1, second),
            ("codes", 0, second),
            ("codes", 1, Duration::ZERO),
            ("codes", 1, Duration::from_millis(1500)),
            ("codes", 1, Duration::from_secs(u64::from(u32::MAX) + 1)),
        ] {
            let error = LimitRule::new(name, highest, window).expect_err("not a rule");
            assert!(matches!(error, LimiterError::InvalidRule { .. }));
            assert_eq!(error.error_code(), "LIMITER_001");
            assert_eq!(error.http_status_code(), 500);
        }
        assert!(LimitRule::new("codes", 1, second).is_ok());
        assert!(LimitRule::new("codes", 1, Duration::from_secs(u32::MAX.into())).is_ok());
    }

    #[traced_test]
    #[test]
    fn a_refused_rule_is_logged_with_what_it_was_given() {
        let refused = LimitRule::new("codes", 0, Duration::from_secs(60));
        assert!(matches!(refused, Err(LimiterError::InvalidRule { .. })));
        assert!(logs_contain(
            "fundamental.limiter.rule{name=\"codes\" highest=0 window=60s}"
        ));
        assert!(logs_contain("error=InvalidRule"));
    }

    #[test]
    fn a_window_before_the_epoch_ends_after_its_moments() {
        let rule = LimitRule::new("codes", 1, Duration::from_secs(60)).expect("a rule");
        assert_eq!(rule.window_ends_at(-1), 0);
        assert_eq!(rule.window_ends_at(-60), 0);
        assert_eq!(rule.window_ends_at(-61), -60);
    }
}
