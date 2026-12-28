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
//!
//! # Example
//!
//! An app mounts a hub on the `WsRouter` it serves, next to its own login route, and opens a
//! client on a connection to it (features `hub`, `client` and `fake`):
//!
//! ```rust,no_run
//! use fundamental_core::{AnyError, AuthenticatedPrincipal, Identifier as _};
//! use fundamental_ws::WsRouter;
//! use fundamental_ws_client::{WsLink, keep_connected};
//! use fundamental_yrs::client::{DocumentClient, serve};
//! use fundamental_yrs::hub::{
//!     DocumentAccess, DocumentClock, DocumentGate, DocumentHub, DocumentHubBuilder, WsConnection,
//! };
//! use fundamental_yrs::{DocumentId, MemoryDocumentStore, SharedDocument};
//! use std::cell::RefCell;
//! use std::sync::Arc;
//! use std::time::Instant;
//! use uuid::Uuid;
//!
//! /// The app's rule: here everyone who signed in may write.
//! struct Everyone;
//!
//! impl DocumentGate for Everyone {
//!     type Principal = AuthenticatedPrincipal;
//!
//!     async fn open(
//!         &self,
//!         _: &AuthenticatedPrincipal,
//!         _: DocumentId,
//!     ) -> Result<DocumentAccess, AnyError> {
//!         Ok(DocumentAccess::Write)
//!     }
//!
//!     async fn update(
//!         &self,
//!         _: &AuthenticatedPrincipal,
//!         _: DocumentId,
//!         _before: &SharedDocument,
//!         _after: &SharedDocument,
//!     ) -> Result<bool, AnyError> {
//!         Ok(true)
//!     }
//! }
//!
//! struct SystemClock;
//!
//! impl DocumentClock for SystemClock {
//!     fn now(&self) -> Instant {
//!         Instant::now()
//!     }
//! }
//!
//! /// The server: the hub's routes go on the router the app serves. Call it inside the Tokio
//! /// runtime that serves the router.
//! fn mounted() -> WsRouter {
//!     // The memory store stands in for the app's own `DocumentStore`.
//!     let store = MemoryDocumentStore::default();
//!     let hub: Arc<DocumentHub<_, _, _, WsConnection>> =
//!         Arc::new(DocumentHubBuilder::new(store, Everyone, SystemClock).build());
//!     hub.routes()
//!         .into_iter()
//!         .fold(WsRouter::new(), WsRouter::route)
//! }
//!
//! /// The client: it keeps what the editor changed, opens the document on every connection
//! /// and sends what the hub lacks.
//! async fn opened(typed: &[u8]) {
//!     let (client, _events) = DocumentClient::new(DocumentId::from_inner(Uuid::nil()));
//!     let client = RefCell::new(client);
//!     client.borrow_mut().change(typed).expect("an update of the editor");
//!     // The app signs in on the link first; then the client serves the document on it.
//!     keep_connected("wss://example.test/ws", async |link: &WsLink| {
//!         serve(&client, link).await
//!     })
//!     .await;
//! }
//! ```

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
