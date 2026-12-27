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
        assert_eq!(from_value::<ServerPush>(wire).expect("a push"), push);
    }
}
