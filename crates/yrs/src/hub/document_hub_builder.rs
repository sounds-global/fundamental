//! [`DocumentHubBuilder`]: what a hub is made of, and its bounds.

use crate::DocumentStore;
use crate::hub::hub_limits::HubLimits;
use crate::hub::{DocumentClock, DocumentConnection, DocumentGate, DocumentHub};

/// Builds a [`DocumentHub`] from its store, its gate and its clock.
#[must_use]
pub struct DocumentHubBuilder<S, G, K> {
    store: S,
    gate: G,
    clock: K,
    limits: HubLimits,
}

impl<S: DocumentStore, G: DocumentGate, K: DocumentClock> DocumentHubBuilder<S, G, K> {
    /// Starts a hub that keeps documents in `store`, asks `gate` on every open and every
    /// update, and reads the time from `clock`.
    pub fn new(store: S, gate: G, clock: K) -> Self {
        Self {
            store,
            gate,
            clock,
            limits: HubLimits::default(),
        }
    }

    /// The most bytes an update or a state vector of a client may hold, 1 MiB unless set;
    /// a longer one is refused before it is decoded.
    pub fn max_message_bytes(mut self, bytes: usize) -> Self {
        self.limits.max_message_bytes = bytes;
        self
    }

    /// The most documents one connection may have open at once, 64 unless set; an open past
    /// it is answered `closed`, and opening a document the connection already has open counts
    /// once.
    pub fn max_open_documents(mut self, documents: usize) -> Self {
        self.limits.max_open_documents = documents;
        self
    }

    /// The hub, for connections of type `C`.
    #[must_use]
    pub fn build<C>(self) -> DocumentHub<S, G, K, C>
    where
        C: DocumentConnection<Principal = G::Principal>,
    {
        DocumentHub::new(self.store, self.gate, self.clock, self.limits)
    }
}
