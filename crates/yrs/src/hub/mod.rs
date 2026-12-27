//! What a hub is built from: the app's [`DocumentGate`], the [`DocumentConnection`] a hub answers
//! on and its [`DocumentClock`], with a `MemoryConnection` and a `HandSetClock` behind the
//! feature `fake` for tests without a socket or waiting.

mod document_access;
mod document_clock;
mod document_connection;
mod document_gate;
#[cfg(feature = "fake")]
mod hand_set_clock;
#[cfg(feature = "fake")]
mod memory_connection;

pub use document_access::DocumentAccess;
pub use document_clock::DocumentClock;
pub use document_connection::{ConnectionError, DocumentConnection};
pub use document_gate::DocumentGate;
#[cfg(feature = "fake")]
pub use hand_set_clock::HandSetClock;
#[cfg(feature = "fake")]
pub use memory_connection::MemoryConnection;
