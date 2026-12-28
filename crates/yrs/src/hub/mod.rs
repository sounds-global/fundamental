//! The server side of co-editing: a [`DocumentHub`] keeps the people with a document open in
//! step. It is built from a store, the app's [`DocumentGate`] and a [`DocumentClock`], and
//! answers on a [`DocumentConnection`]; a `MemoryConnection` and a `HandSetClock` behind the
//! feature `fake` stand in for a socket and the time in tests.
//!
//! [`DocumentHub::routes`] mounts a hub on a `WsRouter` of `fundamental_ws`, where a socket is
//! a [`WsConnection`], and a [`DocumentBus`] keeps the hubs on one store in step. Presence, who
//! is on a document and where, goes to its subscribers under the [`PresenceIdentity`] the
//! app's [`DocumentIdentities`] give. The app's [`DocumentProjection`] is shown the document
//! after each accepted update, by whom ([`DocumentActor`]) and when, in the unit of work that
//! appends the update; a change the app's own code makes goes the same way through
//! [`DocumentHub::apply`], which answers a [`HubError`] when it is not kept. A log that grew
//! past the hub's [`CompactionPolicy`] is compacted: a snapshot is written and the updates it
//! stands for are removed.

mod compaction_policy;
mod document_access;
mod document_actor;
mod document_bus;
mod document_clock;
mod document_connection;
mod document_gate;
mod document_hub;
mod document_hub_builder;
mod document_identities;
mod document_limits;
mod document_projection;
#[cfg(feature = "fake")]
mod hand_set_clock;
mod hub_error;
mod hub_limits;
mod local_document_bus;
#[cfg(feature = "fake")]
mod memory_connection;
mod no_projection;
mod open_document;
mod presence;
mod presence_identity;
mod unnamed_identities;
mod ws_connection;
mod ws_routes;

pub use compaction_policy::CompactionPolicy;
pub use document_access::DocumentAccess;
pub use document_actor::DocumentActor;
pub use document_bus::DocumentBus;
pub use document_clock::DocumentClock;
pub use document_connection::{ConnectionError, DocumentConnection};
pub use document_gate::DocumentGate;
pub use document_hub::DocumentHub;
pub use document_hub_builder::DocumentHubBuilder;
pub use document_identities::DocumentIdentities;
pub use document_limits::DocumentLimits;
pub use document_projection::DocumentProjection;
#[cfg(feature = "fake")]
pub use hand_set_clock::HandSetClock;
pub use hub_error::HubError;
pub use local_document_bus::LocalDocumentBus;
#[cfg(feature = "fake")]
pub use memory_connection::MemoryConnection;
pub use no_projection::NoProjection;
pub use presence_identity::PresenceIdentity;
pub use unnamed_identities::UnnamedIdentities;
pub use ws_connection::WsConnection;
