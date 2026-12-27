//! [`DocumentConnection`]: one person's connection, as a hub sees it.

use crate::wire::ServerMessage;
use fundamental_macros::Error;

/// The transport a hub answers on: a socket of `fundamental_ws`, or memory in a test.
pub trait DocumentConnection: Send + Sync + 'static {
    /// Who the app says a connection is.
    type Principal: Send + Sync + 'static;

    /// Who is connected, or `None` for a connection that has not signed in; a hub opens nothing
    /// for it.
    fn principal(&self) -> Option<&Self::Principal>;

    /// Queues `message` for the person and never waits, so a slow reader holds up nobody else.
    ///
    /// # Errors
    /// [`ConnectionError::QueueFull`] when the person reads too slowly, and
    /// [`ConnectionError::Gone`] when the connection has ended. The message is dropped.
    fn send(&self, message: ServerMessage) -> Result<(), ConnectionError>;

    /// Ends the connection; the person may connect and open again. Ending it twice does nothing.
    fn disconnect(&self);
}

/// Why a [`DocumentConnection`] did not take a message.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ConnectionError {
    /// The connection's queue holds as many messages as it may.
    #[error(
        code = "YRS_008",
        message = "The connection is too slow. Reconnect to continue",
        developer_message = "the connection's queue is full at {capacity} messages",
        status = 503,
        retryable
    )]
    QueueFull {
        /// How many messages the queue holds at most.
        capacity: usize,
    },

    /// The connection has ended.
    #[error(
        code = "YRS_009",
        message = "The connection was lost. Reconnect to continue",
        developer_message = "the connection has ended",
        status = 503,
        retryable
    )]
    Gone,
}

#[cfg(test)]
mod tests {
    use super::ConnectionError;
    use fundamental_core::Error as _;

    #[test]
    fn every_variant_carries_its_own_code() {
        let cases = [
            (ConnectionError::QueueFull { capacity: 2 }, "YRS_008"),
            (ConnectionError::Gone, "YRS_009"),
        ];
        for (error, code) in cases {
            assert_eq!(error.error_code(), code);
            assert_eq!(error.http_status_code(), 503, "{code}");
            assert!(error.is_retryable(), "{code}");
        }
    }
}
