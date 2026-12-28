use std::time::Duration;

/// What became of a message handed to a push service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a subscription that is gone is deleted, and a message to try again is sent again"]
pub enum PushOutcome {
    /// The push service has the message. Whether the browser got it is not known.
    Delivered,
    /// The subscription has ended: delete it.
    Gone,
    /// The push service will not take this message, now or later.
    Refused,
    /// The push service cannot take the message now: send it again later.
    TryAgain {
        /// How long the service asks to wait, when it says so.
        after: Option<Duration>,
    },
}
