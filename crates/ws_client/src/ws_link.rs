//! [`WsLink`] — one connected socket that carries requests and server pushes.

use std::fmt::{Debug, Formatter, Result as FmtResult};

use fundamental_ws_wire::WsEnvelope;
use futures::Stream;
use serde_json::Value;
use tracing::instrument;

use crate::connect_failure::ConnectFailure;
use crate::connection::Transport;
use crate::platform::PlatformTransport;
use crate::reconnect_hint::ReconnectHint;
use crate::{TransportError, WsPush};

/// One connected WebSocket: requests correlated to their replies, and the server's pushes.
///
/// [`keep_connected`](crate::keep_connected) hands one to each session it runs.
pub struct WsLink {
    transport: PlatformTransport,
}

impl Debug for WsLink {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("WsLink")
            .field("lost", &self.is_lost())
            .finish_non_exhaustive()
    }
}

impl WsLink {
    /// Connects to `url` (`ws://…` or `wss://…`) once, without reconnecting.
    ///
    /// # Errors
    /// Returns [`TransportError::Connect`] if the connection cannot be established.
    #[instrument(err(Debug))]
    pub async fn connect(url: &str) -> Result<Self, TransportError> {
        Self::connect_hinted(url)
            .await
            .map_err(|failure| failure.error)
    }

    /// Connects, keeping a refused upgrade's retry hint beside the error.
    pub(crate) async fn connect_hinted(url: &str) -> Result<Self, ConnectFailure> {
        Ok(Self {
            transport: PlatformTransport::connect(url).await?,
        })
    }

    /// Returns the next request id, for the `request_id` a request carries in its data.
    pub fn next_request_id(&self) -> u64 {
        self.transport.next_request_id()
    }

    /// Sends `envelope` and awaits the reply whose `request_id` matches.
    ///
    /// # Errors
    /// Returns [`TransportError::Protocol`] if the server answers with an error,
    /// [`TransportError::Timeout`] if it does not answer in time, [`TransportError::Closed`]
    /// if the socket is gone, and [`TransportError::Codec`] if `envelope` cannot be encoded.
    #[instrument(skip(self, envelope), fields(action = %envelope.action), err(Debug))]
    pub async fn request(
        &self,
        request_id: u64,
        envelope: WsEnvelope,
    ) -> Result<Value, TransportError> {
        self.transport.request(request_id, envelope).await
    }

    /// Takes the stream of every server push that is not a `slice.change`; `None` once taken.
    ///
    /// The stream ends when the socket closes.
    pub fn pushes(&self) -> Option<impl Stream<Item = WsPush> + Unpin + use<>> {
        self.transport.take_pushes()
    }

    /// Whether the connection is gone: closed, or a request went unanswered past its deadline.
    pub fn is_lost(&self) -> bool {
        self.transport.is_lost()
    }

    /// The retry hint the server's close frame carried (1001 or 1013).
    pub(crate) fn close_hint(&self) -> Option<ReconnectHint> {
        self.transport.close_hint()
    }
}
