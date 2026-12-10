use std::time::Duration;

use chrono::{DateTime, Utc};
use fundamental_macros::Error;

use crate::schedule_jobs::in_supported_years;

/// The longest interval in seconds: 366 days.
const MAX_SECS: u32 = 366 * 24 * 60 * 60;

/// How often a repeating job is due: a whole number of seconds from one second up to 366 days.
///
/// An interval below one second cannot be built, so no repeating job can become due more often
/// than once a second.
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_jobs::JobInterval;
///
/// let every_minute = JobInterval::new(Duration::from_secs(60))?;
/// assert_eq!(every_minute.as_secs(), 60);
/// assert!(JobInterval::new(Duration::from_millis(500)).is_err());
/// # Ok::<(), fundamental_jobs::JobIntervalError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobInterval {
    secs: u32,
}

impl JobInterval {
    /// The shortest interval: one second.
    pub const MIN: Self = Self { secs: 1 };

    /// The longest interval: 366 days.
    pub const MAX: Self = Self { secs: MAX_SECS };

    /// The interval `interval` is, when it is a whole number of seconds from one second up to
    /// 366 days.
    ///
    /// # Errors
    ///
    /// [`JobIntervalError::Zero`] for a zero `interval`, [`JobIntervalError::BelowOneSecond`]
    /// for one shorter than a second, [`JobIntervalError::NotWholeSeconds`] for one with a
    /// fraction of a second, and [`JobIntervalError::AboveMaximum`] for one longer than 366 days.
    pub fn new(interval: Duration) -> Result<Self, JobIntervalError> {
        if interval.is_zero() {
            return Err(JobIntervalError::Zero);
        }
        let nanos = interval.as_nanos();
        if interval < Duration::from_secs(1) {
            return Err(JobIntervalError::BelowOneSecond { nanos });
        }
        if interval.subsec_nanos() != 0 {
            return Err(JobIntervalError::NotWholeSeconds { nanos });
        }
        match u32::try_from(interval.as_secs()) {
            Ok(secs) if secs <= MAX_SECS => Ok(Self { secs }),
            _ => Err(JobIntervalError::AboveMaximum {
                secs: interval.as_secs(),
            }),
        }
    }

    /// The interval in seconds.
    #[must_use]
    pub const fn as_secs(self) -> u64 {
        self.secs as u64
    }

    /// The interval as a [`Duration`].
    #[must_use]
    pub const fn as_duration(self) -> Duration {
        Duration::from_secs(self.as_secs())
    }

    /// The next occurrence after `instant`: the smallest whole multiple of this interval since
    /// the Unix epoch that lies strictly after `instant`.
    ///
    /// A 60-second interval is due on every whole minute, a one-day interval at UTC midnight.
    /// An `instant` that is itself an occurrence is followed by the next one, never by itself.
    /// The result is a whole number of seconds, so whole microseconds as the job table keeps
    /// them.
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use chrono::{TimeZone, Utc};
    /// use fundamental_jobs::JobInterval;
    ///
    /// let every_quarter_hour = JobInterval::new(Duration::from_secs(15 * 60))?;
    /// let instant = Utc.with_ymd_and_hms(2026, 12, 10, 16, 35, 22).unwrap();
    /// let next = every_quarter_hour.next_occurrence(instant)?;
    /// assert_eq!(next, Utc.with_ymd_and_hms(2026, 12, 10, 16, 45, 0).unwrap());
    /// # Ok::<(), fundamental_jobs::JobIntervalError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`JobIntervalError::OccurrenceOutOfRange`] when the next occurrence lies outside the years
    /// 2000 to 2200 the job table holds.
    pub fn next_occurrence(
        self,
        instant: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, JobIntervalError> {
        // `timestamp` counts whole seconds toward negative infinity, so an instant inside a
        // second shares that second's grid position and is still followed by the next instant.
        let every = i64::from(self.secs);
        instant
            .timestamp()
            .div_euclid(every)
            .checked_add(1)
            .and_then(|count| count.checked_mul(every))
            .and_then(|secs| DateTime::from_timestamp(secs, 0))
            .filter(|next| in_supported_years(*next))
            .ok_or_else(|| JobIntervalError::OccurrenceOutOfRange {
                secs: self.as_secs(),
                instant: instant.to_rfc3339(),
            })
    }
}

/// Why a duration is not a [`JobInterval`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum JobIntervalError {
    /// An interval of zero.
    #[error(
        code = "JOBS_INTERVAL_001",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of zero is refused: a repeating job's interval is at least one second",
        status = 500
    )]
    Zero,

    /// An interval shorter than one second.
    #[error(
        code = "JOBS_INTERVAL_002",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of {nanos}ns is refused: a repeating job's interval is at least one second",
        status = 500
    )]
    BelowOneSecond {
        /// The interval refused, in nanoseconds.
        nanos: u128,
    },

    /// An interval that is not a whole number of seconds.
    #[error(
        code = "JOBS_INTERVAL_003",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of {nanos}ns is refused: a repeating job's interval is a whole number of seconds",
        status = 500
    )]
    NotWholeSeconds {
        /// The interval refused, in nanoseconds.
        nanos: u128,
    },

    /// An interval longer than 366 days.
    #[error(
        code = "JOBS_INTERVAL_004",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of {secs}s is refused: a repeating job's interval is at most 366 days",
        status = 500
    )]
    AboveMaximum {
        /// The interval refused, in whole seconds.
        secs: u64,
    },

    /// The next occurrence after an instant would lie outside the years 2000 to 2200.
    #[error(
        code = "JOBS_INTERVAL_005",
        message = "A repeating job's next occurrence is out of range",
        developer_message = "the next occurrence of {secs}s after {instant} is outside the years 2000 to 2200",
        status = 500
    )]
    OccurrenceOutOfRange {
        /// The interval, in whole seconds.
        secs: u64,
        /// The instant the occurrence was asked after.
        instant: String,
    },
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone};
    use fundamental_core::Error as _;

    use super::*;

    fn every(secs: u64) -> JobInterval {
        JobInterval::new(Duration::from_secs(secs)).expect("a valid interval")
    }

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("an RFC 3339 instant")
            .to_utc()
    }

    #[test]
    fn an_instant_between_two_grid_instants_is_due_at_the_later() {
        let cases = [
            (1, "2026-12-10T16:35:22.5Z", "2026-12-10T16:35:23Z"),
            (60, "2026-12-10T16:35:22Z", "2026-12-10T16:36:00Z"),
            (15 * 60, "2026-12-10T16:35:22Z", "2026-12-10T16:45:00Z"),
            (60 * 60, "2026-12-10T16:35:22Z", "2026-12-10T17:00:00Z"),
            (86_400, "2026-12-10T16:35:22Z", "2026-12-11T00:00:00Z"),
        ];
        for (secs, instant, next) in cases {
            let next_occurrence = every(secs).next_occurrence(at(instant)).expect("in range");
            assert_eq!(next_occurrence, at(next), "every {secs}s after {instant}");
        }
    }

    #[test]
    fn an_instant_on_the_grid_is_due_at_the_following_grid_instant() {
        let cases = [
            (1, "2026-12-10T16:35:22Z", "2026-12-10T16:35:23Z"),
            (60, "2026-12-10T16:35:00Z", "2026-12-10T16:36:00Z"),
            (15 * 60, "2026-12-10T16:45:00Z", "2026-12-10T17:00:00Z"),
            (60 * 60, "2026-12-10T17:00:00Z", "2026-12-10T18:00:00Z"),
            (86_400, "2026-12-10T00:00:00Z", "2026-12-11T00:00:00Z"),
        ];
        for (secs, instant, next) in cases {
            let next_occurrence = every(secs).next_occurrence(at(instant)).expect("in range");
            assert_eq!(next_occurrence, at(next), "every {secs}s after {instant}");
        }
    }

    #[test]
    fn an_instant_a_nanosecond_past_the_grid_is_due_at_the_following_grid_instant() {
        let instant = at("2026-12-10T16:35:00Z") + TimeDelta::nanoseconds(1);
        let next_occurrence = every(60).next_occurrence(instant).expect("in range");
        assert_eq!(next_occurrence, at("2026-12-10T16:36:00Z"));
    }

    #[test]
    fn a_daily_occurrence_lands_on_utc_midnight() {
        let instant = DateTime::parse_from_rfc3339("2026-12-10T23:30:00-05:00")
            .expect("an RFC 3339 instant")
            .to_utc();
        let next_occurrence = every(86_400).next_occurrence(instant).expect("in range");
        assert_eq!(next_occurrence, at("2026-12-12T00:00:00Z"));
    }

    #[test]
    fn the_next_occurrence_is_a_whole_number_of_microseconds() {
        let instant = Utc
            .timestamp_opt(1_900_000_000, 123_456_789)
            .single()
            .expect("an instant");
        let next_occurrence = every(1).next_occurrence(instant).expect("in range");
        assert_eq!(next_occurrence.timestamp_subsec_nanos(), 0);
        assert_eq!(next_occurrence.timestamp(), 1_900_000_001);
    }

    #[test]
    fn a_next_occurrence_outside_the_supported_years_is_refused() {
        for (secs, instant) in [
            (1, "1999-12-31T23:59:58Z"),
            (1, "2199-12-31T23:59:59Z"),
            (366 * 86_400, "2199-12-01T00:00:00Z"),
        ] {
            let error = every(secs)
                .next_occurrence(at(instant))
                .expect_err("refused");
            assert_eq!(error.error_code(), "JOBS_INTERVAL_005", "{instant}");
            assert_eq!(error.http_status_code(), 500);
        }
    }

    #[test]
    fn the_first_and_last_supported_occurrences_are_kept() {
        let first = every(1)
            .next_occurrence(at("1999-12-31T23:59:59Z"))
            .expect("in range");
        assert_eq!(first, at("2000-01-01T00:00:00Z"));
        let last = every(1)
            .next_occurrence(at("2199-12-31T23:59:58Z"))
            .expect("in range");
        assert_eq!(last, at("2199-12-31T23:59:59Z"));
    }

    #[test]
    fn one_second_and_366_days_are_the_bounds_accepted() {
        for secs in [1, 366 * 86_400] {
            let interval = JobInterval::new(Duration::from_secs(secs)).expect("accepted");
            assert_eq!(interval.as_secs(), secs);
            assert_eq!(interval.as_duration(), Duration::from_secs(secs));
        }
        assert_eq!(JobInterval::MIN.as_secs(), 1);
        assert_eq!(JobInterval::MAX.as_secs(), 31_622_400);
    }

    #[test]
    fn each_broken_bound_is_refused_with_its_own_code_and_message() {
        let cases = [
            (Duration::ZERO, "JOBS_INTERVAL_001", "at least one second"),
            (
                Duration::from_nanos(999_999_999),
                "JOBS_INTERVAL_002",
                "at least one second",
            ),
            (
                Duration::from_millis(1_500),
                "JOBS_INTERVAL_003",
                "a whole number of seconds",
            ),
            (
                Duration::from_secs(366 * 86_400 + 1),
                "JOBS_INTERVAL_004",
                "at most 366 days",
            ),
            (
                Duration::from_secs(u64::MAX),
                "JOBS_INTERVAL_004",
                "at most 366 days",
            ),
        ];
        for (interval, code, bound) in cases {
            let error = JobInterval::new(interval).expect_err("refused");
            assert_eq!(error.error_code(), code, "{interval:?}");
            assert_eq!(error.http_status_code(), 500);
            let message = error.developer_message().expect("a developer message");
            assert!(message.contains(bound), "{message}");
        }
    }
}
