//! [`ServerPush`]: what a hub tells a client unasked.

use crate::DocumentId;
use crate::wire::EncodedBytes;
use serde::{Deserialize, Serialize};

/// What someone else did to a document a client has open, or that the hub closed it for the
/// client, as an `{action, data}` envelope with no `request_id`: it answers nothing the client
/// sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", content = "data")]
#[non_exhaustive]
pub enum ServerPush {
    /// Another writer's update, already in the store.
    #[serde(rename = "document.update")]
    Update {
        /// The document the update is for.
        document: DocumentId,
        /// The update.
        update: EncodedBytes,
    },
    /// Who is on a document and where: the states of other connections, each under the
    /// identity the hub gave it.
    #[serde(rename = "document.presence")]
    Presence {
        /// The document they are on.
        document: DocumentId,
        /// Their states in Yjs's awareness encoding. Someone who left has the state `null`.
        presence: EncodedBytes,
    },
    /// The client no longer has the document open on this hub: it is sent nothing more about
    /// it, as after an answer [`closed`](crate::wire::ReplyStatus::Closed).
    #[serde(rename = "document.closed")]
    Closed {
        /// The document that was closed for the client.
        document: DocumentId,
    },
}

impl ServerPush {
    /// The push's action as it is on the wire, for a span or an event.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Update { .. } => "document.update",
            Self::Presence { .. } => "document.presence",
            Self::Closed { .. } => "document.closed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ServerPush;
    use crate::DocumentId;
    use crate::wire::EncodedBytes;
    use fundamental_core::Identifier as _;
    use serde_json::{Value, from_value, json, to_value};
    use uuid::Uuid;

    fn push() -> ServerPush {
        ServerPush::Update {
            document: DocumentId::from_inner(Uuid::from_u128(7)),
            update: EncodedBytes::encode(&[0, 0]),
        }
    }

    fn wire() -> Value {
        json!({
            "action": "document.update",
            "data": {
                "document": "00000000-0000-0000-0000-000000000007",
                "update": "AAA=",
            },
        })
    }

    #[test]
    fn an_update_of_another_writer_names_its_document() {
        assert_eq!(to_value(push()).expect("json"), wire());
    }

    #[test]
    fn a_client_reads_the_update_a_hub_pushed() {
        assert_eq!(from_value::<ServerPush>(wire()).expect("a push"), push());
    }

    #[test]
    fn action_is_the_word_the_push_is_serialised_with() {
        let serialised = to_value(push()).expect("json");

        assert_eq!(push().action(), "document.update");
        assert_eq!(serialised["action"], push().action());
    }

    #[test]
    fn presence_of_others_names_its_document_and_its_action() {
        let presence = ServerPush::Presence {
            document: DocumentId::from_inner(Uuid::from_u128(7)),
            presence: EncodedBytes::encode(&[0, 0]),
        };
        let wire = json!({
            "action": "document.presence",
            "data": {
                "document": "00000000-0000-0000-0000-000000000007",
                "presence": "AAA=",
            },
        });

        assert_eq!(presence.action(), "document.presence");
        assert_eq!(to_value(&presence).expect("json"), wire);
        assert_eq!(from_value::<ServerPush>(wire).expect("a push"), presence);
    }

    #[test]
    fn presence_without_its_bytes_is_not_read() {
        let read = from_value::<ServerPush>(json!({
            "action": "document.presence",
            "data": { "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }

    #[test]
    fn a_document_closed_by_the_hub_names_its_document_and_its_action() {
        let closed = ServerPush::Closed {
            document: DocumentId::from_inner(Uuid::from_u128(7)),
        };
        let wire = json!({
            "action": "document.closed",
            "data": { "document": "00000000-0000-0000-0000-000000000007" },
        });

        assert_eq!(closed.action(), "document.closed");
        assert_eq!(to_value(&closed).expect("json"), wire);
        assert_eq!(from_value::<ServerPush>(wire).expect("a push"), closed);
    }

    #[test]
    fn a_closed_document_without_its_id_is_not_read() {
        let read = from_value::<ServerPush>(json!({ "action": "document.closed", "data": {} }));

        assert!(read.is_err());
    }

    #[test]
    fn a_push_with_an_action_no_hub_sends_is_not_read() {
        let read = from_value::<ServerPush>(json!({
            "action": "document.erase",
            "data": { "document": "00000000-0000-0000-0000-000000000007", "update": "AAA=" },
        }));

        assert!(read.is_err());
    }

    #[test]
    fn an_update_without_its_bytes_is_not_read() {
        let read = from_value::<ServerPush>(json!({
            "action": "document.update",
            "data": { "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }
}
