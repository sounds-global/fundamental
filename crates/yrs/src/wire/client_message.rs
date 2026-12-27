//! [`ClientMessage`]: what a client asks of a hub.

use crate::DocumentId;
use crate::wire::EncodedBytes;
use serde::{Deserialize, Serialize};

/// One request of a client about one document, an `{action, data}` envelope a `WsRouter` routes
/// by its action; the hub's answer carries the same `request_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", content = "data")]
#[non_exhaustive]
pub enum ClientMessage {
    /// Open a document: the hub answers with what the client lacks and subscribes it.
    #[serde(rename = "document.open")]
    Open {
        /// The sender's own number for this request.
        request_id: u64,
        /// The document to open.
        document: DocumentId,
        /// The state vector of the client's copy.
        state_vector: EncodedBytes,
    },
    /// Apply an update to a document the client has open.
    #[serde(rename = "document.update")]
    Update {
        /// The sender's own number for this request.
        request_id: u64,
        /// The document the update is for.
        document: DocumentId,
        /// The update.
        update: EncodedBytes,
    },
    /// Leave a document.
    #[serde(rename = "document.close")]
    Close {
        /// The sender's own number for this request.
        request_id: u64,
        /// The document to leave.
        document: DocumentId,
    },
    /// Show the others on a document where the client is: its cursor or selection.
    #[serde(rename = "document.presence")]
    Presence {
        /// The sender's own number for this request.
        request_id: u64,
        /// The document the client is on.
        document: DocumentId,
        /// The client's own state in Yjs's awareness encoding.
        presence: EncodedBytes,
    },
}

impl ClientMessage {
    /// The sender's number, which the answer carries back.
    #[must_use]
    pub fn request_id(&self) -> u64 {
        match self {
            Self::Open { request_id, .. }
            | Self::Update { request_id, .. }
            | Self::Close { request_id, .. }
            | Self::Presence { request_id, .. } => *request_id,
        }
    }

    /// The document the request is about.
    #[must_use]
    pub fn document(&self) -> DocumentId {
        match self {
            Self::Open { document, .. }
            | Self::Update { document, .. }
            | Self::Close { document, .. }
            | Self::Presence { document, .. } => *document,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClientMessage;
    use crate::DocumentId;
    use crate::wire::EncodedBytes;
    use fundamental_core::Identifier as _;
    use fundamental_ws_wire::WsEnvelope;
    use serde_json::{from_str, from_value, json, to_string};
    use uuid::Uuid;

    fn document() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    fn each_kind() -> [(ClientMessage, &'static str); 4] {
        let (request_id, document) = (41, document());
        [
            (
                ClientMessage::Open {
                    request_id,
                    document,
                    state_vector: EncodedBytes::encode(&[0]),
                },
                "document.open",
            ),
            (
                ClientMessage::Update {
                    request_id,
                    document,
                    update: EncodedBytes::encode(&[0, 0]),
                },
                "document.update",
            ),
            (
                ClientMessage::Close {
                    request_id,
                    document,
                },
                "document.close",
            ),
            (
                ClientMessage::Presence {
                    request_id,
                    document,
                    presence: EncodedBytes::encode(&[0]),
                },
                "document.presence",
            ),
        ]
    }

    #[test]
    fn a_client_message_is_an_envelope_a_ws_router_can_route() {
        for (message, action) in each_kind() {
            let text = to_string(&message).expect("json");

            let envelope: WsEnvelope = from_str(&text).expect("the envelope of fundamental_ws");

            assert_eq!(envelope.action, action);
            assert_eq!(envelope.data["request_id"], 41, "{action}");
            let routed: ClientMessage = from_value(json!({
                "action": envelope.action,
                "data": envelope.data,
            }))
            .expect("the message a handler rebuilds from its action and data");
            assert_eq!(routed, message);
        }
    }

    #[test]
    fn an_update_names_its_document_and_carries_base64() {
        let message: ClientMessage = from_value(json!({
            "action": "document.update",
            "data": {
                "request_id": 9,
                "document": "00000000-0000-0000-0000-000000000007",
                "update": "AAA=",
            },
        }))
        .expect("an update");

        assert_eq!(message.request_id(), 9);
        assert_eq!(message.document(), document());
        assert_eq!(
            message,
            ClientMessage::Update {
                request_id: 9,
                document: document(),
                update: EncodedBytes::encode(&[0, 0]),
            }
        );
    }

    #[test]
    fn a_message_without_a_request_id_is_not_read() {
        let read = from_value::<ClientMessage>(json!({
            "action": "document.close",
            "data": { "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }

    #[test]
    fn presence_without_its_bytes_is_not_read() {
        let read = from_value::<ClientMessage>(json!({
            "action": "document.presence",
            "data": { "request_id": 1, "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }

    #[test]
    fn an_action_no_document_has_is_not_read() {
        let read = from_value::<ClientMessage>(json!({
            "action": "document.delete",
            "data": { "request_id": 1, "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }
}
