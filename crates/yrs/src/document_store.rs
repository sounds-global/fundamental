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
///
/// What has to be kept together goes through a unit of work: [`begin`](Self::begin) starts
/// one, [`append_in`](Self::append_in) appends in it, the app writes its own rows through it,
/// and [`commit`](Self::commit) keeps all of it or nothing. A unit of work that is dropped
/// keeps nothing.
///
/// A log is kept short by compaction: a snapshot of the whole log is put, and then
/// [`trim`](Self::trim) removes the updates it stands for. The two are separate steps, and a
/// document loads the same between them and after them.
pub trait DocumentStore: Send + Sync + 'static {
    /// What is written together: for a database its transaction, which the app's own code
    /// writes through as well. Dropping it gives up everything done in it.
    type UnitOfWork: Send;

    /// Starts a unit of work.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not start one.
    fn begin(&self) -> impl Future<Output = Result<Self::UnitOfWork, StoreError>> + Send;

    /// Appends `update` to the log of `document` in `work` and answers the sequence number it
    /// has once `work` is committed. Nobody else sees the update before that, and nobody else
    /// is given that number.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not take it.
    fn append_in(
        &self,
        work: &mut Self::UnitOfWork,
        document: DocumentId,
        update: &[u8],
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;

    /// Keeps everything done in `work`, or nothing of it.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not keep it; nothing of `work` is kept.
    fn commit(&self, work: Self::UnitOfWork)
    -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Appends `update` to the log of `document` and answers its sequence number: a unit of
    /// work of that one append.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not keep it.
    fn append(
        &self,
        document: DocumentId,
        update: &[u8],
    ) -> impl Future<Output = Result<u64, StoreError>> + Send {
        async move {
            let mut work = self.begin().await?;
            let sequence = self.append_in(&mut work, document, update).await?;
            self.commit(work).await?;
            Ok(sequence)
        }
    }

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

    /// Removes the updates of `document` that the snapshot kept stands for, and answers how
    /// many it removed: 0 when no snapshot is kept or nothing is left to remove. What a load
    /// answers and the sequence numbers given later are as before.
    ///
    /// # Errors
    /// [`StoreError::Unavailable`] if the store could not remove them; a part that was removed
    /// stays removed, and trimming again removes the rest.
    fn trim(&self, document: DocumentId) -> impl Future<Output = Result<u64, StoreError>> + Send;
}
