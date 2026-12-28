//! Shared documents: a [`SharedDocument`] is a Yjs document with a [`DocumentId`], moved between
//! people as encoded updates and kept behind a [`DocumentStore`] as a log of them. A
//! [`DocumentCursor`] is a place in its text that moves with the text.
//!
//! The feature `wire` adds the messages a hub and a client exchange (`wire`), which build for
//! the browser; `hub` adds the hub (`hub::DocumentHub`, made by `hub::DocumentHubBuilder`), the
//! server side of co-editing that keeps the people on one document in step, and what it is
//! built from: the app's gate, the connection a hub answers on, its clock, the bus between
//! hubs and the app's projection of a document to its read tables. `hub` is a server feature: it
//! mounts on a `WsRouter` of `fundamental_ws`. `client` adds the other side
//! (`client::DocumentClient`), for the browser and for native code.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod bounded_reader;
#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "conformance")]
mod conformance;
mod document_cursor;
mod document_error;
mod document_id;
mod document_store;
#[cfg(feature = "hub")]
pub mod hub;
#[cfg(feature = "fake")]
mod memory_document_store;
#[cfg(feature = "fake")]
mod memory_unit_of_work;
mod shared_document;
mod store_error;
mod stored_document;
mod update_shape;
#[cfg(feature = "wire")]
pub mod wire;

#[cfg(feature = "conformance")]
pub use conformance::Conformance;
pub use document_cursor::DocumentCursor;
pub use document_error::DocumentError;
pub use document_id::DocumentId;
pub use document_store::DocumentStore;
#[cfg(feature = "fake")]
pub use memory_document_store::MemoryDocumentStore;
#[cfg(feature = "fake")]
pub use memory_unit_of_work::MemoryUnitOfWork;
pub use shared_document::SharedDocument;
pub use store_error::StoreError;
pub use stored_document::StoredDocument;
