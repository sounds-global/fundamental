//! [`ReplyStatus`]: how a hub answered one client message.

use serde::{Deserialize, Serialize};

/// What became of one client message; an answer always carries one, and never an `error` object,
/// so one answer never fails a client's other pending requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReplyStatus {
    /// The hub did what was asked; for an update, the store has it.
    Acknowledged,
    /// The hub did not do it and nothing changed; the client keeps the document open.
    Refused,
    /// The client no longer has the document open on this hub: its access ended, or it never
    /// opened it. It may open it again.
    Closed,
}

#[cfg(test)]
mod tests {
    use super::ReplyStatus;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn each_status_has_its_own_word_on_the_wire() {
        let words = [
            ReplyStatus::Acknowledged,
            ReplyStatus::Refused,
            ReplyStatus::Closed,
        ]
        .map(|status| to_value(status).expect("a string"));

        assert_eq!(
            words,
            [json!("acknowledged"), json!("refused"), json!("closed")]
        );
    }

    #[test]
    fn a_word_that_is_no_status_is_not_read() {
        let read = from_value::<ReplyStatus>(json!("accepted"));

        assert!(read.is_err());
    }
}
