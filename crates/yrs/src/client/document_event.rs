//! [`DocumentEvent`]: what a client tells the app about its document.

use crate::client::SaveState;
use std::fmt::{Debug, Formatter, Result as FmtResult};

/// One thing that happened to the document of a
/// [`DocumentClient`](crate::client::DocumentClient); its `Debug` shows lengths and never the
/// bytes, which are a document's content.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentEvent {
    /// Others changed the document. Never sent for the client's own change.
    Changed {
        /// The changed parts as a Yjs update: an editor applies it to its own Yjs document and
        /// redraws only that.
        update: Vec<u8>,
    },
    /// Where the others on the document are.
    Presence {
        /// Their states as the Yjs awareness update the hub sent.
        presence: Vec<u8>,
    },
    /// [`state`](crate::client::DocumentClient::state) changed.
    State(SaveState),
    /// The server refused a local change, and every local change it had not acknowledged is
    /// gone: the local document is the server's again. The document stays open.
    Refused {
        /// The server's document as a Yjs update that opens on its own. An editor cannot take
        /// back what it applied: it starts a new Yjs document from this.
        snapshot: Vec<u8>,
    },
    /// The document was closed for this client, which sends nothing more.
    Closed,
}

impl Debug for DocumentEvent {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        match self {
            Self::Changed { update } => bytes(f, "Changed", update),
            Self::Presence { presence } => bytes(f, "Presence", presence),
            Self::State(state) => f.debug_tuple("State").field(state).finish(),
            Self::Refused { snapshot } => bytes(f, "Refused", snapshot),
            Self::Closed => f.write_str("Closed"),
        }
    }
}

/// Shows an event by its name and how many bytes it carries.
fn bytes(f: &mut Formatter<'_>, name: &str, bytes: &[u8]) -> FmtResult {
    f.debug_struct(name).field("bytes", &bytes.len()).finish()
}

#[cfg(test)]
mod tests {
    use super::DocumentEvent;
    use crate::client::SaveState;

    #[test]
    fn debug_shows_how_many_bytes_an_event_carries_and_none_of_them() {
        let shown = [
            DocumentEvent::Changed {
                update: b"secret".to_vec(),
            },
            DocumentEvent::Presence {
                presence: b"secret".to_vec(),
            },
            DocumentEvent::Refused {
                snapshot: b"secret".to_vec(),
            },
        ]
        .map(|event| format!("{event:?}"));

        assert_eq!(
            shown,
            [
                "Changed { bytes: 6 }",
                "Presence { bytes: 6 }",
                "Refused { bytes: 6 }"
            ]
        );
    }

    #[test]
    fn debug_shows_an_event_without_bytes_whole() {
        let shown = [
            DocumentEvent::State(SaveState::Waiting),
            DocumentEvent::Closed,
        ]
        .map(|event| format!("{event:?}"));

        assert_eq!(shown, ["State(Waiting)", "Closed"]);
    }
}
