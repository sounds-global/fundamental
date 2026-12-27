//! Shared documents: a [`SharedDocument`] is a Yjs document with a [`DocumentId`], moved between
//! people as encoded updates and kept behind a [`DocumentStore`] as a log of them.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod bounded_reader;
#[cfg(feature = "conformance")]
mod conformance;
mod document_error;
mod document_id;
mod document_store;
#[cfg(feature = "fake")]
mod memory_document_store;
mod shared_document;
mod store_error;
mod stored_document;
mod update_shape;

#[cfg(feature = "conformance")]
pub use conformance::Conformance;
pub use document_error::DocumentError;
pub use document_id::DocumentId;
pub use document_store::DocumentStore;
#[cfg(feature = "fake")]
pub use memory_document_store::MemoryDocumentStore;
pub use shared_document::SharedDocument;
pub use store_error::StoreError;
pub use stored_document::StoredDocument;
