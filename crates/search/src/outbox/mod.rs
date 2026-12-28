//! The path from a committed change to the index, on the outbox.

mod document_source;
mod index_change;
mod index_relay;

pub use document_source::DocumentSource;
pub use index_change::IndexChange;
pub use index_relay::IndexRelay;
