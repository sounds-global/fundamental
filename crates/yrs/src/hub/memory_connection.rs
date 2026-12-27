//! A connection held in memory, for tests of a hub without a socket.

use crate::hub::{ConnectionError, DocumentConnection};
use crate::wire::ServerMessage;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::instrument;

/// A [`DocumentConnection`] whose messages wait in memory until the test reads them with
/// [`received`](Self::received); clones are one connection.
pub struct MemoryConnection<P> {
    shared: Arc<Shared<P>>,
}

impl<P> MemoryConnection<P> {
    /// A connection of `principal` (`None` for one that has not signed in) whose queue holds at
    /// most `capacity` unread messages.
    #[must_use]
    pub fn new(principal: Option<P>, capacity: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                principal,
                capacity,
                state: Mutex::default(),
            }),
        }
    }

    /// Takes the oldest message the hub sent and the test has not read; what was sent before a
    /// disconnect can still be read after it.
    #[must_use]
    pub fn received(&self) -> Option<ServerMessage> {
        self.state().queue.pop_front()
    }

    /// Whether the connection has not been ended.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        !self.state().gone
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl<P> Clone for MemoryConnection<P> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<P: Send + Sync + 'static> DocumentConnection for MemoryConnection<P> {
    type Principal = P;

    fn principal(&self) -> Option<&P> {
        self.shared.principal.as_ref()
    }

    #[instrument(level = "debug", skip_all)]
    fn send(&self, message: ServerMessage) -> Result<(), ConnectionError> {
        let capacity = self.shared.capacity;
        let mut state = self.state();
        if state.gone {
            return Err(ConnectionError::Gone);
        }
        if state.queue.len() >= capacity {
            return Err(ConnectionError::QueueFull { capacity });
        }
        state.queue.push_back(message);
        Ok(())
    }

    #[instrument(level = "debug", skip_all)]
    fn disconnect(&self) {
        self.state().gone = true;
    }
}

/// What every clone of one connection holds.
struct Shared<P> {
    principal: Option<P>,
    capacity: usize,
    state: Mutex<State>,
}

/// The unread messages, and whether the connection has ended.
#[derive(Default)]
struct State {
    queue: VecDeque<ServerMessage>,
    gone: bool,
}

#[cfg(test)]
mod tests {
    use super::MemoryConnection;
    use crate::hub::{ConnectionError, DocumentConnection};
    use crate::wire::{ReplyStatus, ServerMessage};

    fn answer(request_id: u64) -> ServerMessage {
        ServerMessage::answer(request_id, ReplyStatus::Acknowledged)
    }

    #[test]
    fn messages_are_read_in_the_order_they_were_sent() {
        let connection = MemoryConnection::new(Some("ada"), 2);
        let hub_side = connection.clone();

        hub_side.send(answer(1)).expect("room for one");
        hub_side.send(answer(2)).expect("room for two");

        assert_eq!(connection.received(), Some(answer(1)));
        assert_eq!(connection.received(), Some(answer(2)));
        assert_eq!(connection.received(), None);
    }

    #[test]
    fn a_full_queue_refuses_the_next_message_and_keeps_the_rest() {
        let connection = MemoryConnection::new(Some("ada"), 1);
        connection.send(answer(1)).expect("room for one");

        let error = connection.send(answer(2)).expect_err("no room");

        assert!(matches!(error, ConnectionError::QueueFull { capacity: 1 }));
        assert_eq!(connection.received(), Some(answer(1)));
        assert_eq!(connection.received(), None);
    }

    #[test]
    fn a_disconnected_connection_takes_no_message() {
        let connection = MemoryConnection::new(Some("ada"), 4);
        connection.send(answer(1)).expect("room for one");

        connection.disconnect();
        connection.disconnect();
        let error = connection.send(answer(2)).expect_err("it has ended");

        assert!(matches!(error, ConnectionError::Gone));
        assert!(!connection.is_connected());
        assert_eq!(connection.received(), Some(answer(1)));
    }

    #[test]
    fn a_connection_knows_its_principal_or_that_it_has_none() {
        let signed_in = MemoryConnection::new(Some("ada"), 1);
        let anonymous = MemoryConnection::<&str>::new(None, 1);

        assert_eq!(signed_in.principal(), Some(&"ada"));
        assert_eq!(anonymous.principal(), None);
        assert!(signed_in.is_connected());
    }
}
