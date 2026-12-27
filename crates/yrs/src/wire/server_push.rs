//! [`ServerPush`]: what a hub tells a client unasked.

use crate::DocumentId;
use crate::wire::EncodedBytes;
use serde::{Deserialize, Serialize};

/// What someone else did to a document a client has open, as an `{action, data}` envelope with
/// no `request_id`: it answers nothing the client sent.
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
}

impl ServerPush {
    /// The push's action as it is on the wire, for a span or an event.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Update { .. } => "document.update",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ServerPush;
    use crate::DocumentId;
    use crate::wire::EncodedBytes;
    use fundamental_core::Identifier as _;
    use serde_json::{from_value, json, to_value};
    use uuid::Uuid;

    #[test]
    fn an_update_of_another_writer_names_its_document() {
        let push = ServerPush::Update {
            document: DocumentId::from_inner(Uuid::from_u128(7)),
            update: EncodedBytes::encode(&[0, 0]),
        };
        let wire = json!({
            "action": "document.update",
            "data": {
                "document": "00000000-0000-0000-0000-000000000007",
                "update": "AAA=",
            },
        });

        assert_eq!(to_value(&push).expect("json"), wire);
        assert_eq!(wire["action"], push.action());
        assert_eq!(from_value::<ServerPush>(wire).expect("a push"), push);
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
