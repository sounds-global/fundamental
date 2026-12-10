//! The job kinds the suites schedule: the deadlines this deploy counts, and an older deploy's.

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

/// An older deploy that knows only one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
pub enum OldDeadline {
    #[variant(value = "hold.lapse")]
    HoldLapse,
}

impl JobKind for OldDeadline {}
