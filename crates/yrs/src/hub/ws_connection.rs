//! [`WsConnection`]: a socket of `fundamental_ws`, as a hub sees it.

use crate::hub::{ConnectionError, DocumentConnection};
use crate::wire::ServerMessage;
use fundamental_core::AuthenticatedPrincipal;
use fundamental_ws::{WsContext, WsError};
use tracing::{debug, instrument};

/// A [`DocumentConnection`] over one socket: its principal is the [`AuthenticatedPrincipal`]
/// bound to the socket, a message goes out without waiting, and a socket whose queue is full
/// is closed as a slow peer.
///
/// [`DocumentHub::routes`](crate::hub::DocumentHub::routes) makes one for each socket and
/// hands the hub the same one for every message of it.
pub struct WsConnection {
    context: WsContext,
}

impl WsConnection {
    /// The connection of the socket `context` belongs to.
    #[must_use]
    pub fn new(context: WsContext) -> Self {
        Self { context }
    }
}

impl DocumentConnection for WsConnection {
    type Principal = AuthenticatedPrincipal;

    fn principal(&self) -> Option<&AuthenticatedPrincipal> {
        self.context.principal()
    }

    #[instrument(
        level = "debug",
        skip_all,
        fields(connection_id = %self.context.connection_id(), capacity = self.context.send_buffer())
    )]
    fn send(&self, message: ServerMessage) -> Result<(), ConnectionError> {
        self.context.try_send(message).map_err(|refusal| {
            let queue_full = matches!(refusal, WsError::QueueFull);
            debug!(queue_full, "the message is dropped");
            if queue_full {
                let capacity = self.context.send_buffer();
                ConnectionError::QueueFull { capacity }
            } else {
                ConnectionError::Gone
            }
        })
    }

    fn disconnect(&self) {
        self.context.close();
    }
}
