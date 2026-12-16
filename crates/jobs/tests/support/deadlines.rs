//! The job kinds the suites schedule: the deadlines this deploy counts, and an older deploy's.

use std::time::Duration;

use fundamental_jobs::JobKind;
use fundamental_macros::Variant;

/// Four deadlines an app might count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
pub enum Deadline {
    #[variant(value = "hold.lapse")]
    HoldLapse,
    #[variant(value = "bouwcheck.due")]
    BouwcheckDue,
    Reminder,
    #[variant(value = "pin.auto-close")]
    AutoClose,
}

impl JobKind for Deadline {}

/// One repeating kind, due every two seconds, beside a one-shot one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
pub enum Ticking {
    #[variant(value = "tick.two-seconds")]
    Tick,
    #[variant(value = "hold.lapse")]
    HoldLapse,
}

impl JobKind for Ticking {
    fn every(&self) -> Option<Duration> {
        match self {
            Self::Tick => Some(Duration::from_secs(2)),
            Self::HoldLapse => None,
        }
    }
}

/// An older deploy that knows only one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
pub enum OldDeadline {
    #[variant(value = "hold.lapse")]
    HoldLapse,
}

impl JobKind for OldDeadline {}
