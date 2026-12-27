//! [`DocumentHubBuilder`]: what a hub is made of, and its bounds.

use crate::DocumentStore;
use crate::hub::{DocumentClock, DocumentConnection, DocumentGate, DocumentHub};

/// The most bytes an update or a state vector may hold unless the builder is told otherwise.
const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// Builds a [`DocumentHub`] from its store, its gate and its clock.
#[must_use]
pub struct DocumentHubBuilder<S, G, K> {
    store: S,
    gate: G,
    clock: K,
    max_message_bytes: usize,
}

impl<S: DocumentStore, G: DocumentGate, K: DocumentClock> DocumentHubBuilder<S, G, K> {
    /// Starts a hub that keeps documents in `store`, asks `gate` on every open and every
    /// update, and reads the time from `clock`.
    pub fn new(store: S, gate: G, clock: K) -> Self {
        Self {
            store,
            gate,
            clock,
            max_message_bytes: MAX_MESSAGE_BYTES,
        }
    }

    /// The most bytes an update or a state vector of a client may hold, 1 MiB unless set;
    /// a longer one is refused before it is decoded.
    pub fn max_message_bytes(mut self, bytes: usize) -> Self {
        self.max_message_bytes = bytes;
        self
    }

    /// The hub, for connections of type `C`.
    #[must_use]
    pub fn build<C>(self) -> DocumentHub<S, G, K, C>
    where
        C: DocumentConnection<Principal = G::Principal>,
    {
        DocumentHub::new(self.store, self.gate, self.clock, self.max_message_bytes)
    }
}
