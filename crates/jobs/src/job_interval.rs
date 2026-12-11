use std::fmt::Debug;
use std::time::Duration;

use chrono::{DateTime, Utc};
use fundamental_macros::Error;
use tracing::{error, instrument};

use crate::supported_years::in_supported_years;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobInterval {
    secs: u32,
}

impl JobInterval {
    /// The interval `interval` is, when it is a whole number of seconds from one second up to
    /// 366 days.
    ///
    /// # Errors
    ///
    /// [`JobIntervalError::Zero`] for a zero `interval`, [`JobIntervalError::BelowOneSecond`]
    /// for one shorter than a second, [`JobIntervalError::NotWholeSeconds`] for one with a
    /// fraction of a second, and [`JobIntervalError::AboveMaximum`] for one longer than 366 days.
    #[instrument(name = "jobs.interval", skip_all, fields(?interval))]
    pub fn new(interval: Duration) -> Result<Self, JobIntervalError> {
        Self::declared(interval).inspect_err(log_refusal)
    }

    /// The interval a job kind declares, refused as [`Self::new`] refuses it but not logged: the
    /// refusal is one problem of the kind set, reported with the others.
    pub(crate) fn declared(interval: Duration) -> Result<Self, JobIntervalError> {
        whole_secs_in_bounds(interval).map(|secs| Self { secs })
    }

    /// The interval in seconds.
    #[must_use]
    pub const fn as_secs(self) -> u64 {
        self.secs as u64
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
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`JobOccurrenceError::OutOfRange`] when the next occurrence lies outside the years 2000
    /// to 2200 the job table holds.
    #[instrument(name = "jobs.next_occurrence", skip(self), fields(secs = self.secs, %instant))]
    pub fn next_occurrence(
        self,
        instant: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, JobOccurrenceError> {
        next_grid_instant(self.secs, instant)
            .filter(|next| in_supported_years(*next))
            .ok_or_else(|| JobOccurrenceError::OutOfRange {
                secs: self.as_secs(),
                instant: instant.to_rfc3339(),
            })
            .inspect_err(log_refusal)
    }
}

/// Logs a refusal as an error event of the current span, as `#[instrument(err(Debug))]` would.
///
/// Kept out of the instrumented operations: the `err` expansion alone pushes a synchronous
/// function past the cognitive complexity limit.
fn log_refusal(refusal: &impl Debug) {
    error!(error = ?refusal);
}

/// The whole seconds `interval` is, when it lies from one second up to 366 days.
fn whole_secs_in_bounds(interval: Duration) -> Result<u32, JobIntervalError> {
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
        Ok(secs) if secs <= MAX_SECS => Ok(secs),
        _ => Err(JobIntervalError::AboveMaximum {
            secs: interval.as_secs(),
        }),
    }
}

/// The smallest whole multiple of `secs` seconds since the Unix epoch strictly after `instant`,
/// or `None` when it overflows what a [`DateTime`] holds.
fn next_grid_instant(secs: u32, instant: DateTime<Utc>) -> Option<DateTime<Utc>> {
    // `timestamp` counts whole seconds toward negative infinity, so an instant inside a second
    // shares that second's grid position and is still followed by the next instant.
    let every = i64::from(secs);
    instant
        .timestamp()
        .div_euclid(every)
        .checked_add(1)
        .and_then(|count| count.checked_mul(every))
        .and_then(|next| DateTime::from_timestamp(next, 0))
}

/// The refusal to build a [`JobInterval`] from a duration that is not a valid interval.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum JobIntervalError {
    /// An interval of zero.
    #[error(
        code = "JOBS_020",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of zero is refused: a repeating job's interval is at least one second",
        status = 500
    )]
    Zero,

    /// An interval shorter than one second.
    #[error(
        code = "JOBS_021",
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
        code = "JOBS_022",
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
        code = "JOBS_023",
        message = "A repeating job's interval is not valid",
        developer_message = "an interval of {secs}s is refused: a repeating job's interval is at most 366 days",
        status = 500
    )]
    AboveMaximum {
        /// The interval refused, in whole seconds.
        secs: u64,
    },
}

/// The refusal to answer a [`JobInterval`]'s next occurrence after an instant.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum JobOccurrenceError {
    /// The next occurrence would lie outside the years 2000 to 2200 the job table holds.
    #[error(
        code = "JOBS_024",
        message = "A repeating job's next occurrence is out of range",
        developer_message = "the next occurrence of {secs}s after {instant} is outside the years 2000 to 2200",
        status = 500
    )]
    OutOfRange {
        /// The interval, in whole seconds.
        secs: u64,
        /// The instant the occurrence was asked after, in RFC 3339.
        instant: String,
    },
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone};
    use fundamental_core::Error as _;

    use super::*;
    use crate::test_log::logged;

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
            assert!(
                matches!(
                    &error,
                    JobOccurrenceError::OutOfRange { secs: refused_secs, instant: refused_at }
                        if *refused_secs == secs && *refused_at == at(instant).to_rfc3339()
                ),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "JOBS_024", "{instant}");
            assert_eq!(error.http_status_code(), 500);
        }
    }

    #[test]
    fn an_out_of_range_occurrence_names_the_interval_and_the_instant() {
        let instant = at("2199-12-31T23:59:59Z");
        let error = every(60).next_occurrence(instant).expect_err("refused");
        let message = error.developer_message().expect("a developer message");
        assert!(message.contains("60s"), "{message}");
        assert!(message.contains(&instant.to_rfc3339()), "{message}");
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

    /// Asserts that `log` holds an error event, inside the span `span` opens, logging `error`.
    fn assert_error_in_span(log: &str, span: &str, error: &str) {
        assert!(
            log.lines().any(|line| line.contains("ERROR")
                && line.contains(&format!("{span}:"))
                && line.contains(&format!("error={error}"))),
            "no error event `{error}` inside `{span}` in the logs:\n{log}"
        );
    }

    #[test]
    fn a_refused_interval_is_logged_as_an_error_inside_its_span() {
        let (answer, log) = logged(|| JobInterval::new(Duration::from_millis(500)));

        assert!(answer.is_err());
        assert_error_in_span(
            &log,
            "jobs.interval{interval=500ms}",
            "BelowOneSecond { nanos: 500000000 }",
        );
    }

    #[test]
    fn a_refused_occurrence_is_logged_as_an_error_inside_its_span() {
        let interval = every(60);
        let instant = at("2199-12-31T23:59:59Z");
        let (answer, log) = logged(|| interval.next_occurrence(instant));

        assert!(answer.is_err());
        assert_error_in_span(
            &log,
            "jobs.next_occurrence{secs=60 instant=2199-12-31 23:59:59 UTC}",
            "OutOfRange { secs: 60, instant: \"2199-12-31T23:59:59+00:00\" }",
        );
    }

    #[test]
    fn an_accepted_interval_and_occurrence_log_their_spans_and_no_error() {
        let (answer, log) = logged(|| {
            JobInterval::new(Duration::from_secs(60))
                .ok()
                .map(|interval| interval.next_occurrence(at("2026-12-10T16:35:22Z")))
        });

        assert!(matches!(answer, Some(Ok(_))), "{answer:?}");
        assert!(log.contains("jobs.interval{interval=60s}"), "{log}");
        assert!(
            log.contains("jobs.next_occurrence{secs=60 instant=2026-12-10 16:35:22 UTC}"),
            "{log}"
        );
        assert!(!log.contains("ERROR"), "{log}");
    }

    #[test]
    fn one_second_and_366_days_are_the_bounds_accepted() {
        for secs in [1, 366 * 86_400] {
            let interval = JobInterval::new(Duration::from_secs(secs)).expect("accepted");
            assert_eq!(interval.as_secs(), secs);
        }
    }

    #[test]
    fn each_broken_bound_is_refused_with_its_own_variant_code_and_message() {
        type IsVariant = fn(&JobIntervalError) -> bool;
        let cases: [(Duration, IsVariant, &str, &str); 5] = [
            (
                Duration::ZERO,
                |error| matches!(error, JobIntervalError::Zero),
                "JOBS_020",
                "at least one second",
            ),
            (
                Duration::from_nanos(999_999_999),
                |error| {
                    matches!(
                        error,
                        JobIntervalError::BelowOneSecond { nanos: 999_999_999 }
                    )
                },
                "JOBS_021",
                "at least one second",
            ),
            (
                Duration::from_millis(1_500),
                |error| {
                    matches!(
                        error,
                        JobIntervalError::NotWholeSeconds {
                            nanos: 1_500_000_000
                        }
                    )
                },
                "JOBS_022",
                "a whole number of seconds",
            ),
            (
                Duration::from_secs(366 * 86_400 + 1),
                |error| matches!(error, JobIntervalError::AboveMaximum { secs: 31_622_401 }),
                "JOBS_023",
                "at most 366 days",
            ),
            (
                Duration::from_secs(u64::MAX),
                |error| matches!(error, JobIntervalError::AboveMaximum { secs: u64::MAX }),
                "JOBS_023",
                "at most 366 days",
            ),
        ];
        for (interval, is_variant, code, bound) in cases {
            let error = JobInterval::new(interval).expect_err("refused");
            assert!(is_variant(&error), "{interval:?}: {error:?}");
            assert_eq!(error.error_code(), code, "{interval:?}");
            assert_eq!(error.http_status_code(), 500);
            let message = error.developer_message().expect("a developer message");
            assert!(message.contains(bound), "{message}");
        }
    }
}
