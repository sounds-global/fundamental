//! The server side of co-editing: a [`DocumentHub`] keeps the people with a document open in
//! step. It is built from a store, the app's [`DocumentGate`] and a [`DocumentClock`], and
//! answers on a [`DocumentConnection`]; a `MemoryConnection` and a `HandSetClock` behind the
//! feature `fake` stand in for a socket and the time in tests.

mod document_access;
mod document_clock;
mod document_connection;
mod document_gate;
mod document_hub;
mod document_hub_builder;
#[cfg(feature = "fake")]
mod hand_set_clock;
mod hub_error;
mod hub_limits;
#[cfg(feature = "fake")]
mod memory_connection;
mod open_document;

pub use document_access::DocumentAccess;
pub use document_clock::DocumentClock;
pub use document_connection::{ConnectionError, DocumentConnection};
pub use document_gate::DocumentGate;
pub use document_hub::DocumentHub;
pub use document_hub_builder::DocumentHubBuilder;
#[cfg(feature = "fake")]
pub use hand_set_clock::HandSetClock;
#[cfg(feature = "fake")]
pub use memory_connection::MemoryConnection;
