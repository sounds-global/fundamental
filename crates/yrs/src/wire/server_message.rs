//! [`ServerMessage`]: what a hub sends a client.

use crate::wire::{EncodedBytes, ReplyStatus, ServerPush};
use serde::{Deserialize, Serialize};

/// One message of a hub: the answer to a client message, or a push of what others did.
///
/// An answer has `request_id` and `status` at its top level, where `fundamental_ws_client` looks
/// for them, and never an `error` object; a push has `action` and `data` and no `request_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum ServerMessage {
    /// The answer to the client message with this `request_id`.
    Answer {
        /// The number the client gave its message.
        request_id: u64,
        /// What became of the message.
        status: ReplyStatus,
        /// For an acknowledged open: what the client's copy lacks.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        update: Option<EncodedBytes>,
        /// For an acknowledged open: the state vector of the hub's copy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state_vector: Option<EncodedBytes>,
    },
    /// What someone else did.
    Push(ServerPush),
}

impl ServerMessage {
    /// An answer that carries only its status.
    #[must_use]
    pub fn answer(request_id: u64, status: ReplyStatus) -> Self {
        Self::Answer {
            request_id,
            status,
            update: None,
            state_vector: None,
        }
    }

    /// The answer to an open that was let in: `update` is what the client lacks and
    /// `state_vector` is the hub's own, so the client can send what the hub lacks.
    #[must_use]
    pub fn opened(request_id: u64, update: &[u8], state_vector: &[u8]) -> Self {
        Self::Answer {
            request_id,
            status: ReplyStatus::Acknowledged,
            update: Some(EncodedBytes::encode(update)),
            state_vector: Some(EncodedBytes::encode(state_vector)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ServerMessage;
    use crate::DocumentId;
    use crate::wire::{EncodedBytes, ReplyStatus, ServerPush};
    use fundamental_core::Identifier as _;
    use serde_json::{from_value, json, to_value};
    use uuid::Uuid;

    fn push() -> ServerMessage {
        ServerMessage::Push(ServerPush::Update {
            document: DocumentId::from_inner(Uuid::from_u128(7)),
            update: EncodedBytes::encode(&[0, 0]),
        })
    }

    #[test]
    fn every_answer_carries_a_top_level_request_id_and_a_status() {
        let answers = [
            (ServerMessage::opened(5, &[0, 0], &[0]), "acknowledged"),
            (
                ServerMessage::answer(5, ReplyStatus::Acknowledged),
                "acknowledged",
            ),
            (ServerMessage::answer(5, ReplyStatus::Refused), "refused"),
            (ServerMessage::answer(5, ReplyStatus::Closed), "closed"),
        ];
        for (answer, status) in answers {
            let wire = to_value(&answer).expect("json");
            assert_eq!(wire["request_id"], 5, "{status}");
            assert_eq!(wire["status"], status);
            assert!(wire.get("error").is_none(), "{status}");
            assert!(wire.get("action").is_none(), "{status}");
        }
    }

    #[test]
    fn every_push_carries_an_action_and_data_and_no_request_id() {
        let wire = to_value(push()).expect("json");
        assert_eq!(wire["action"], "document.update");
        assert!(wire["data"].is_object());
        assert!(wire.get("request_id").is_none());
    }

    #[test]
    fn an_answer_to_an_open_carries_the_update_and_the_state_vector() {
        let wire = to_value(ServerMessage::opened(5, &[0, 0], &[0])).expect("json");

        assert_eq!(
            wire,
            json!({
                "request_id": 5,
                "status": "acknowledged",
                "update": "AAA=",
                "state_vector": "AA==",
            })
        );
    }

    #[test]
    fn a_refusal_carries_nothing_but_its_number_and_status() {
        let wire = to_value(ServerMessage::answer(8, ReplyStatus::Refused)).expect("json");

        assert_eq!(wire, json!({ "request_id": 8, "status": "refused" }));
    }

    #[test]
    fn an_answer_with_a_status_no_hub_gives_is_not_read() {
        let read = from_value::<ServerMessage>(json!({ "request_id": 8, "status": "accepted" }));

        assert!(read.is_err());
    }

    #[test]
    fn an_answer_without_a_status_is_not_read() {
        let read = from_value::<ServerMessage>(json!({ "request_id": 8 }));

        assert!(read.is_err());
    }

    #[test]
    fn a_push_with_an_unknown_action_is_not_read() {
        let read = from_value::<ServerMessage>(json!({
            "action": "document.erase",
            "data": { "document": "00000000-0000-0000-0000-000000000007" },
        }));

        assert!(read.is_err());
    }

    #[test]
    fn a_message_that_is_neither_an_answer_nor_a_push_is_not_read() {
        let read = from_value::<ServerMessage>(json!({ "hello": "world" }));

        assert!(read.is_err());
    }

    #[test]
    fn a_client_reads_an_answer_and_a_push_apart() {
        let answer = from_value::<ServerMessage>(json!({ "request_id": 8, "status": "closed" }))
            .expect("an answer");
        let pushed = from_value::<ServerMessage>(to_value(push()).expect("json")).expect("a push");

        assert_eq!(answer, ServerMessage::answer(8, ReplyStatus::Closed));
        assert_eq!(pushed, push());
    }
}
