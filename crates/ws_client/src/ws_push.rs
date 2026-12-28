//! [`WsPush`] — a server push a [`WsLink`](crate::WsLink) hands to its reader.

use serde_json::Value;

/// One unsolicited server message that is not a `slice.change`.
#[derive(Debug, Clone, PartialEq)]
pub struct WsPush {
    /// The action the server named.
    pub action: String,
    /// The payload, `null` when the server sent none.
    pub data: Value,
}
