//! [`SessionOutcome`] — what a session of [`keep_connected`](crate::keep_connected) answers.

/// How a session on a [`WsLink`](crate::WsLink) ended, which decides whether another follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOutcome {
    /// The connection is gone or unusable: reconnect on the schedule and run a new session.
    Lost,
    /// The caller wants no more sessions: the loop returns.
    Done,
}
