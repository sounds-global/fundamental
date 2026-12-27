//! Shared documents: a [`SharedDocument`] is a Yjs document with a [`DocumentId`], moved between
//! people as encoded updates.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod document_error;
mod document_id;
mod shared_document;

pub use document_error::DocumentError;
pub use document_id::DocumentId;
pub use shared_document::SharedDocument;
