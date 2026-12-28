//! [`DocumentHubBuilder`]: what a hub is made of, and its bounds.

use crate::DocumentStore;
use crate::hub::hub_limits::HubLimits;
use crate::hub::{
    CompactionPolicy, DocumentBus, DocumentClock, DocumentConnection, DocumentGate, DocumentHub,
    DocumentIdentities, DocumentLimits, DocumentProjection, LocalDocumentBus, NoProjection,
    UnnamedIdentities,
};

/// Builds a [`DocumentHub`] from its store, its gate and its clock.
#[must_use]
pub struct DocumentHubBuilder<
    S,
    G,
    K,
    B = LocalDocumentBus,
    I = UnnamedIdentities,
    X = NoProjection,
> {
    pub(crate) store: S,
    pub(crate) gate: G,
    pub(crate) clock: K,
    pub(crate) bus: B,
    pub(crate) identities: I,
    pub(crate) projection: X,
    pub(crate) limits: HubLimits,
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
            identities: UnnamedIdentities,
            projection: NoProjection,
            limits: HubLimits::default(),
        }
    }
}

impl<S, G, K, B, I, X> DocumentHubBuilder<S, G, K, B, I, X>
where
    S: DocumentStore,
    G: DocumentGate,
    K: DocumentClock,
    B: DocumentBus,
    I: DocumentIdentities<G::Principal>,
    X: DocumentProjection<S::UnitOfWork, G::Principal>,
{
    /// The hub's end of the bus that carries accepted updates between the hubs on one store;
    /// unless set, the hub is alone on a bus of its own.
    pub fn bus<Other: DocumentBus>(self, bus: Other) -> DocumentHubBuilder<S, G, K, Other, I, X> {
        DocumentHubBuilder {
            store: self.store,
            gate: self.gate,
            clock: self.clock,
            bus,
            identities: self.identities,
            projection: self.projection,
            limits: self.limits,
        }
    }

    /// Who the app says a principal is shown as to the others on a document; unless set,
    /// everyone is shown with an empty id, name and colour.
    pub fn identities<Other>(self, identities: Other) -> DocumentHubBuilder<S, G, K, B, Other, X>
    where
        Other: DocumentIdentities<G::Principal>,
    {
        DocumentHubBuilder {
            store: self.store,
            gate: self.gate,
            clock: self.clock,
            bus: self.bus,
            identities,
            projection: self.projection,
            limits: self.limits,
        }
    }

    /// The app's function from a document to its read tables, shown the document after each
    /// accepted update in the unit of work that appends it; unless set, nothing is projected.
    pub fn projection<Other>(self, projection: Other) -> DocumentHubBuilder<S, G, K, B, I, Other>
    where
        Other: DocumentProjection<S::UnitOfWork, G::Principal>,
    {
        DocumentHubBuilder {
            store: self.store,
            gate: self.gate,
            clock: self.clock,
            bus: self.bus,
            identities: self.identities,
            projection,
            limits: self.limits,
        }
    }

    /// The most bytes the presence of a client may hold, 4096 unless set; a longer one is
    /// refused before it is decoded.
    pub fn max_presence_bytes(mut self, bytes: usize) -> Self {
        self.limits.max_presence_bytes = bytes;
        self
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

    /// When the hub compacts the log of a document, the defaults of [`CompactionPolicy`]
    /// unless set: after an update that takes the log past it, once the update is
    /// acknowledged.
    pub fn compaction(mut self, policy: CompactionPolicy) -> Self {
        self.limits.compaction = policy;
        self
    }

    /// The hub, for connections of type `C`.
    #[must_use]
    pub fn build<C>(self) -> DocumentHub<S, G, K, C, B, I, X>
    where
        C: DocumentConnection<Principal = G::Principal>,
    {
        DocumentHub::new(self)
    }
}
