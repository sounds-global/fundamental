//! The unit of work of the memory store.

use crate::DocumentId;
use futures::lock::OwnedMutexGuard;
use std::fmt::{Debug, Formatter, Result as FmtResult};

/// What a [`MemoryDocumentStore`](crate::MemoryDocumentStore) is asked to keep together: the
/// appends made in it, which the store keeps at the commit. While one is open every other
/// append to that store waits, so do not append outside it before it is committed or dropped.
pub struct MemoryUnitOfWork {
    pub(crate) appended: Vec<(DocumentId, Vec<u8>)>,
    /// Held so that the numbers answered in this unit of work are given to nobody else.
    pub(crate) _writer: OwnedMutexGuard<()>,
}

impl Debug for MemoryUnitOfWork {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("MemoryUnitOfWork")
            .field("appended", &self.appended.len())
            .finish()
    }
}
