use std::collections::BTreeSet;
use std::fmt::Debug;
use std::time::Duration;

use fundamental_core::validate::ValidationErrors;
use fundamental_core::{Error as _, Variant};
use fundamental_db::ident::is_stored_name;

use crate::{JobError, JobInterval};

/// The closed set of jobs an application schedules — `hold.lapse`, `bouwcheck.due`,
/// `invoice.reminder` — declared as the application's own enum with `#[derive(Variant)]`.
///
/// A kind's value is its stored identity: renaming one orphans every pending job of the old name.
///
/// A kind is one-shot unless it declares an interval with [`JobKind::every`], and one enum may
/// mix one-shot and repeating kinds:
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_jobs::JobKind;
/// use fundamental_macros::Variant;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
/// enum Work {
///     #[variant(value = "hold.lapse")]
///     HoldLapse,
///     #[variant(value = "tick")]
///     Tick,
/// }
///
/// impl JobKind for Work {
///     fn every(&self) -> Option<Duration> {
///         match self {
///             Self::HoldLapse => None,
///             Self::Tick => Some(Duration::from_secs(60)),
///         }
///     }
/// }
///
/// assert_eq!(Work::HoldLapse.every(), None);
/// assert_eq!(Work::Tick.every(), Some(Duration::from_secs(60)));
/// ```
pub trait JobKind: Variant + Eq + Send + Sync + Debug {
    /// The interval this kind repeats at, or `None` for a kind that fires once per subject.
    ///
    /// The interval is a whole number of seconds from one second up to 366 days. Any other is
    /// refused, together with the kind set's other problems, when a drain, a surface or the
    /// by-hand firer serving the kind is built. It comes from the code alone: nothing in
    /// settings, the environment or a stored row sets or changes it.
    fn every(&self) -> Option<Duration> {
        None
    }
}

/// Checks `K`'s declared kinds: an empty set, a value out of shape, a value declared twice, an
/// interval out of bounds.
pub(crate) fn validate_kinds<K: JobKind>() -> Result<(), JobError> {
    let mut problems = ValidationErrors::new();
    if K::OPTIONS.is_empty() {
        refuse_no_kind(&mut problems);
    }
    let mut seen = BTreeSet::new();
    for kind in K::OPTIONS {
        let name = kind.value();
        if !is_stored_name(name) {
            problems.add_for_field(
                "kinds",
                "pattern",
                format!("`{name}` is not [a-z][a-z0-9._-]{{0,63}}"),
            );
        }
        if !seen.insert(name) {
            problems.add_for_field("kinds", "duplicate", format!("`{name}` is declared twice"));
        }
        validate_interval(name, kind.every(), &mut problems);
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(JobError::InvalidKinds { problems })
    }
}

/// Records the refusal of the kind `name`'s interval `every` when it lies out of bounds.
fn validate_interval(name: &str, every: Option<Duration>, problems: &mut ValidationErrors) {
    let Some(every) = every else {
        return;
    };
    if let Err(refusal) = JobInterval::declared(every) {
        let bound = refusal.developer_message().unwrap_or_default();
        problems.add_for_field("kinds", "interval", format!("`{name}`: {bound}"));
    }
}

/// Records the refusal of a kind set that declares nothing and of mounts that mount no job.
pub(crate) fn refuse_no_kind(problems: &mut ValidationErrors) {
    problems.add_for_field(
        "kinds",
        "empty",
        "an application declares at least one kind or mounts at least one job",
    );
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_macros::Variant;

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Deadline {
        #[variant(value = "hold.lapse")]
        HoldLapse,
        #[variant(value = "invoice.reminder")]
        Reminder,
    }

    impl JobKind for Deadline {}

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Broken {
        #[variant(value = "Hold Lapse")]
        Shouting,
        #[variant(value = "reminder")]
        Twice,
        #[variant(value = "reminder")]
        Again,
    }

    impl JobKind for Broken {}

    /// Declared by hand, so it can be empty, which the derive refuses.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Nothing {}

    impl Variant for Nothing {
        const KEY: &'static str = "nothing";
        const OPTIONS: &'static [Self] = &[];

        fn value(&self) -> &'static str {
            match *self {}
        }

        fn from_value(_value: &str) -> Option<Self> {
            None
        }
    }

    impl JobKind for Nothing {}

    /// One repeating kind beside a one-shot one.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Tick {
        #[variant(value = "tick.minute")]
        Minute,
        #[variant(value = "hold.lapse")]
        HoldLapse,
    }

    impl JobKind for Tick {
        fn every(&self) -> Option<Duration> {
            match self {
                Self::Minute => Some(Duration::from_secs(60)),
                Self::HoldLapse => None,
            }
        }
    }

    /// Every bound of an interval broken once.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum OutOfBounds {
        #[variant(value = "tick.zero")]
        Zero,
        #[variant(value = "tick.blink")]
        Blink,
        #[variant(value = "tick.fraction")]
        Fraction,
        #[variant(value = "tick.decade")]
        Decade,
    }

    impl JobKind for OutOfBounds {
        fn every(&self) -> Option<Duration> {
            Some(match self {
                Self::Zero => Duration::ZERO,
                Self::Blink => Duration::from_millis(500),
                Self::Fraction => Duration::from_millis(1_500),
                Self::Decade => Duration::from_secs(10 * 365 * 86_400),
            })
        }
    }

    /// A malformed name, and an interval below one second on another kind.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum BrokenTick {
        #[variant(value = "Hold Lapse")]
        Shouting,
        #[variant(value = "tick.blink")]
        Blink,
    }

    impl JobKind for BrokenTick {
        fn every(&self) -> Option<Duration> {
            match self {
                Self::Shouting => None,
                Self::Blink => Some(Duration::from_millis(500)),
            }
        }
    }

    /// The `kinds` problems of `error`, which must be an [`JobError::InvalidKinds`].
    fn kind_problems(error: JobError) -> Vec<(String, String)> {
        assert_eq!(error.error_code(), "JOBS_002");
        let JobError::InvalidKinds { problems } = error else {
            panic!("not an InvalidKinds: {error:?}");
        };
        problems
            .errors_for_field("kinds")
            .iter()
            .map(|problem| (problem.code.clone(), problem.message.clone()))
            .collect()
    }

    #[test]
    fn a_kind_that_declares_no_interval_does_not_repeat() {
        assert_eq!(Deadline::HoldLapse.every(), None);
        assert_eq!(Deadline::Reminder.every(), None);
    }

    #[test]
    fn a_variant_repeats_while_its_sibling_stays_one_shot() {
        assert_eq!(Tick::Minute.every(), Some(Duration::from_secs(60)));
        assert_eq!(Tick::HoldLapse.every(), None);
        assert!(validate_kinds::<Tick>().is_ok());
    }

    #[test]
    fn every_interval_out_of_bounds_is_refused_naming_the_kind_and_the_bound() {
        let problems = kind_problems(validate_kinds::<OutOfBounds>().expect_err("refused"));

        let expected = [
            ("tick.zero", "at least one second"),
            ("tick.blink", "at least one second"),
            ("tick.fraction", "a whole number of seconds"),
            ("tick.decade", "at most 366 days"),
        ];
        assert_eq!(problems.len(), expected.len(), "{problems:?}");
        for ((code, message), (kind, bound)) in problems.iter().zip(expected) {
            assert_eq!(code, "interval");
            assert!(message.contains(&format!("`{kind}`")), "{message}");
            assert!(message.contains(bound), "{message}");
        }
    }

    #[test]
    fn an_interval_out_of_bounds_is_reported_with_the_other_problems_of_the_kinds() {
        let problems = kind_problems(validate_kinds::<BrokenTick>().expect_err("refused"));

        let codes: Vec<_> = problems.iter().map(|(code, _)| code.as_str()).collect();
        assert_eq!(codes, ["pattern", "interval"]);
    }

    #[test]
    fn a_declared_kind_parses_back_from_its_stored_name() {
        assert_eq!(
            Deadline::from_value("hold.lapse"),
            Some(Deadline::HoldLapse)
        );
        assert_eq!(
            Deadline::from_value("invoice.reminder"),
            Some(Deadline::Reminder)
        );
        assert_eq!(Deadline::from_value("hold.expire"), None);
        assert!(validate_kinds::<Deadline>().is_ok());
    }

    #[test]
    fn every_problem_with_the_kinds_is_reported_together() {
        let error = validate_kinds::<Broken>().expect_err("refused");
        assert_eq!(error.error_code(), "JOBS_002");
        let JobError::InvalidKinds { problems } = error else {
            panic!("not an InvalidKinds: {error:?}");
        };
        let codes: Vec<_> = problems
            .errors_for_field("kinds")
            .iter()
            .map(|problem| problem.code.as_str())
            .collect();
        assert_eq!(codes, ["pattern", "duplicate"]);
    }

    #[test]
    fn an_application_with_no_kinds_is_refused() {
        let error = validate_kinds::<Nothing>().expect_err("refused");
        assert_eq!(error.error_code(), "JOBS_002");
    }
}
