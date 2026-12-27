//! [`Presence`]: where one connection is on a document, in Yjs's awareness encoding.

use crate::bounded_reader::BoundedReader;
use crate::hub::PresenceIdentity;
use serde_json::{Value, from_str};

/// A client's presence holds no state, or the states of several clients.
pub(crate) const NOT_ONE_STATE: &str = "presence does not hold the state of one client";
/// A state is neither a JSON object nor `null`.
pub(crate) const NOT_A_STATE: &str = "a presence state is not a JSON object or null";
/// The state is of a client another connection is shown as, or not the sender's earlier one.
pub(crate) const NOT_THE_SENDERS: &str = "presence is of a client that is not the sender's";

/// One awareness state: the Yjs client it is of, its clock, and what that client shows, as
/// JSON whose `user` is the identity the hub gave it.
pub(crate) struct Presence {
    client: u64,
    clock: u32,
    state: String,
}

impl Presence {
    /// Reads what a client sent, which is one state, and puts `identity` in the place of what
    /// the client said of its `user`. The bytes are read with a [`BoundedReader`], so a count
    /// they cannot hold reserves nothing.
    pub(crate) fn read(bytes: &[u8], identity: &PresenceIdentity) -> Result<Self, &'static str> {
        let mut reader = BoundedReader::new(bytes);
        // A state is at least a client, a clock and the length of its JSON.
        if reader.count(3)? != 1 {
            return Err(NOT_ONE_STATE);
        }
        let (client, clock) = (reader.var_u64()?, reader.var_u32()?);
        let state = match from_str(reader.string()?) {
            Ok(Value::Object(mut said)) => {
                said.insert("user".to_owned(), identity.as_user());
                Value::Object(said).to_string()
            }
            Ok(Value::Null) => Value::Null.to_string(),
            _ => return Err(NOT_A_STATE),
        };
        Ok(Self {
            client,
            clock,
            state,
        })
    }

    /// The Yjs client the state is of.
    pub(crate) fn client(&self) -> u64 {
        self.client
    }

    /// Whether the client took its state away: it shows nothing.
    pub(crate) fn is_gone(&self) -> bool {
        self.state == "null"
    }

    /// The state that takes this one away, as Yjs's awareness marks a client that left: `null`
    /// at the same clock, which a later state of the client follows.
    pub(crate) fn gone(&self) -> Self {
        Self {
            client: self.client,
            clock: self.clock,
            state: Value::Null.to_string(),
        }
    }

    /// `shown` as one awareness update, as Yjs encodes it.
    pub(crate) fn encoded(shown: &[&Self]) -> Vec<u8> {
        let mut bytes = Vec::new();
        var(&mut bytes, wide(shown.len()));
        for presence in shown {
            var(&mut bytes, presence.client);
            var(&mut bytes, u64::from(presence.clock));
            var(&mut bytes, wide(presence.state.len()));
            bytes.extend_from_slice(presence.state.as_bytes());
        }
        bytes
    }
}

fn wide(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// Writes `number` as lib0 does: seven bits a byte, lowest first, the high bit set on all but
/// the last.
fn var(bytes: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        bytes.push(number.to_le_bytes()[0] | 0x80);
        number >>= 7;
    }
    bytes.push(number.to_le_bytes()[0]);
}

#[cfg(test)]
mod tests {
    use super::{NOT_A_STATE, NOT_ONE_STATE, Presence};
    use crate::bounded_reader::{COUNT_TOO_LARGE, ENDS_EARLY};
    use crate::hub::PresenceIdentity;
    use serde_json::{Value, from_str, json};
    use yrs::sync::awareness::AwarenessUpdate;
    use yrs::updates::decoder::Decode;

    fn ada() -> PresenceIdentity {
        PresenceIdentity::new("user-1", "Ada", "#c2185b")
    }

    /// One state of client 300 at clock 2, as a client sends it.
    fn sent(state: &str) -> Vec<u8> {
        let length = u8::try_from(state.len()).expect("a short state");
        [&[1, 0xac, 0x02, 2, length][..], state.as_bytes()].concat()
    }

    fn refusal(bytes: &[u8]) -> &'static str {
        Presence::read(bytes, &ada()).err().expect("a refusal")
    }

    #[test]
    fn what_was_read_is_an_awareness_update_yjs_decodes_with_the_hubs_identity() {
        let said = r#"{"cursor":5,"user":{"name":"Grace"}}"#;
        let presence = Presence::read(&sent(said), &ada()).expect("a presence");

        let encoded = Presence::encoded(&[&presence, &presence]);
        let decoded = AwarenessUpdate::decode_v1(&encoded).expect("an awareness update");

        let (client, entry) = decoded.clients.iter().next().expect("a state");
        let state: Value = from_str(&entry.json).expect("json");
        assert_eq!(
            (client.get(), entry.clock, presence.client()),
            (300, 2, 300)
        );
        assert_eq!(
            state,
            json!({
                "cursor": 5,
                "user": { "id": "user-1", "name": "Ada", "color": "#c2185b" },
            })
        );
    }

    #[test]
    fn a_state_taken_away_stays_null() {
        let presence = Presence::read(&sent("null"), &ada()).expect("a presence");

        assert!(presence.is_gone());
    }

    #[test]
    fn what_takes_a_state_away_is_null_for_its_client_at_its_clock() {
        let presence = Presence::read(&sent(r#"{"cursor":5}"#), &ada()).expect("a presence");

        let encoded = Presence::encoded(&[&presence.gone()]);

        assert!(presence.gone().is_gone());
        assert_eq!(encoded, sent("null"));
    }

    #[test]
    fn a_count_the_bytes_cannot_hold_is_refused() {
        assert_eq!(refusal(&[0xff, 0xff, 0xff, 0xff, 0x0f]), COUNT_TOO_LARGE);
    }

    #[test]
    fn the_states_of_two_clients_are_refused() {
        assert_eq!(
            refusal(&[2, 1, 0, 2, b'{', b'}', 2, 0, 2, b'{', b'}']),
            NOT_ONE_STATE
        );
    }

    #[test]
    fn no_state_is_refused() {
        assert_eq!(refusal(&[0]), NOT_ONE_STATE);
    }

    #[test]
    fn a_state_that_is_no_object_is_refused() {
        assert_eq!(refusal(&sent("[1]")), NOT_A_STATE);
    }

    #[test]
    fn a_state_cut_short_is_refused() {
        assert_eq!(refusal(&[1, 0x80, 0x80, 0x80]), ENDS_EARLY);
    }
}
