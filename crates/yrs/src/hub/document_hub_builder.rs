//! [`DocumentHubBuilder`]: what a hub is made of, and its bounds.

use crate::DocumentStore;
use crate::hub::hub_limits::HubLimits;
use crate::hub::{
    DocumentBus, DocumentClock, DocumentConnection, DocumentGate, DocumentHub, DocumentLimits,
    LocalDocumentBus,
};

/// Builds a [`DocumentHub`] from its store, its gate and its clock.
#[must_use]
pub struct DocumentHubBuilder<S, G, K, B = LocalDocumentBus> {
    store: S,
    gate: G,
    clock: K,
    bus: B,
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
            bus: LocalDocumentBus::new(),
            limits: HubLimits::default(),
        }
    }
}

impl<S, G, K, B> DocumentHubBuilder<S, G, K, B>
where
    S: DocumentStore,
    G: DocumentGate,
    K: DocumentClock,
    B: DocumentBus,
{
    /// The hub's end of the bus that carries accepted updates between the hubs on one store;
    /// unless set, the hub is alone on a bus of its own.
    pub fn bus<Other: DocumentBus>(self, bus: Other) -> DocumentHubBuilder<S, G, K, Other> {
        DocumentHubBuilder {
            store: self.store,
            gate: self.gate,
            clock: self.clock,
            bus,
            limits: self.limits,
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

    /// How large an update and the document after it may be, the defaults of
    /// [`DocumentLimits`] unless set; an update over either is answered `refused` before the
    /// gate is asked. An update is held to `max_message_bytes` as well.
    pub fn limits(mut self, limits: DocumentLimits) -> Self {
        self.limits.document = limits;
        self
    }

    /// The hub, for connections of type `C`.
    #[must_use]
    pub fn build<C>(self) -> DocumentHub<S, G, K, C, B>
    where
        C: DocumentConnection<Principal = G::Principal>,
    {
        DocumentHub::new(self.store, self.gate, self.clock, self.bus, self.limits)
    }
}
