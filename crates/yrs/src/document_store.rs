//! The storage port.

use crate::{DocumentId, StoreError, StoredDocument};
use std::future::Future;

/// Where shared documents are kept: the port an app's own tables implement.
///
/// A document is kept as a log of updates, numbered from 1 in the order they were appended, and
/// at most one snapshot that stands for every update up to a sequence number. The contract,
/// which `Conformance` (feature `conformance`) checks: the sequence numbers of one document rise
/// by one with no gap, also when callers append at once; an append or a snapshot is kept whole
/// or not at all; a document nobody wrote to loads empty.
pub trait DocumentStore: Send + Sync + 'static {
    /// Appends `update` to the log of `document` and answers its sequence number.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not keep it.
    fn append(
        &self,
        document: DocumentId,
        update: &[u8],
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;

    /// The latest snapshot of `document` with the updates after it, in order. A document the
    /// store does not know is empty.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not read it.
    fn load(
        &self,
        document: DocumentId,
    ) -> impl Future<Output = Result<StoredDocument, StoreError>> + Send;

    /// Keeps `snapshot` as standing for every update of `document` up to the sequence number
    /// `up_to`. The log is left as it is. A snapshot older than the one kept is dropped, since
    /// the one kept already stands for it.
    ///
    /// # Errors
    /// [`StoreError::SnapshotAhead`] if the log has not reached `up_to`;
    /// [`StoreError::Unavailable`] if the store could not keep it.
    fn put_snapshot(
        &self,
        document: DocumentId,
        up_to: u64,
        snapshot: &[u8],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
