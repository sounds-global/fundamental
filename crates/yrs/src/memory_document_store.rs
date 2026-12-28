//! A document store held in memory, for tests and previews.

use crate::{DocumentId, DocumentStore, MemoryUnitOfWork, StoreError, StoredDocument};
use fundamental_core::AnyError;
use fundamental_macros::Error;
use futures::lock::Mutex as WriterLock;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::{debug, instrument};

/// A [`DocumentStore`] held in memory; clones share one store, and it forgets everything when
/// the last is dropped.
#[derive(Clone, Default)]
pub struct MemoryDocumentStore {
    documents: Arc<Mutex<HashMap<DocumentId, Held>>>,
    unavailable: Arc<AtomicBool>,
    /// Held by the one unit of work that is open.
    writer: Arc<WriterLock<()>>,
}

impl MemoryDocumentStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every call from now on fail with [`StoreError::Unavailable`] and keep nothing,
    /// as a store that cannot be reached does, until it is set back to `false`. What the store
    /// already holds stays.
    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    fn documents(&self) -> Result<MutexGuard<'_, HashMap<DocumentId, Held>>, StoreError> {
        if self.unavailable.load(Ordering::SeqCst) {
            debug!("the store was set unavailable");
            return Err(StoreError::Unavailable {
                cause: AnyError::new(MemoryStoreError::SetUnavailable),
            });
        }
        Ok(self
            .documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner))
    }
}

impl DocumentStore for MemoryDocumentStore {
    type UnitOfWork = MemoryUnitOfWork;

    #[instrument(level = "debug", skip_all)]
    async fn begin(&self) -> Result<MemoryUnitOfWork, StoreError> {
        drop(self.documents()?);
        Ok(MemoryUnitOfWork {
            appended: Vec::new(),
            _writer: Arc::clone(&self.writer).lock_owned().await,
        })
    }

    #[instrument(level = "debug", skip_all, fields(document = %document, bytes = update.len()))]
    async fn append_in(
        &self,
        work: &mut MemoryUnitOfWork,
        document: DocumentId,
        update: &[u8],
    ) -> Result<u64, StoreError> {
        let kept = self.documents()?.get(&document).map_or(0, Held::last);
        work.appended.push((document, update.to_vec()));
        let own = work.appended.iter().filter(|(of, _)| *of == document);
        Ok(kept + own.count() as u64)
    }

    #[instrument(level = "debug", skip_all, fields(appended = work.appended.len()))]
    async fn commit(&self, work: MemoryUnitOfWork) -> Result<(), StoreError> {
        let mut documents = self.documents()?;
        for (document, update) in work.appended {
            documents.entry(document).or_default().updates.push(update);
        }
        Ok(())
    }

    #[instrument(level = "debug", skip_all, fields(document = %document))]
    async fn load(&self, document: DocumentId) -> Result<StoredDocument, StoreError> {
        let documents = self.documents()?;
        let Some(held) = documents.get(&document) else {
            debug!("an unknown document loads empty");
            return Ok(StoredDocument::default());
        };
        let updates = held.updates.get(held.covered()..).unwrap_or_default();
        let updates = updates.to_vec();
        Ok(StoredDocument::new(held.snapshot.clone(), updates))
    }

    #[instrument(level = "debug", skip_all, fields(document = %document, up_to, bytes = snapshot.len()))]
    async fn put_snapshot(
        &self,
        document: DocumentId,
        up_to: u64,
        snapshot: &[u8],
    ) -> Result<(), StoreError> {
        let mut documents = self.documents()?;
        let held = documents.entry(document).or_default();
        let last = held.last();
        if up_to > last {
            return Err(StoreError::SnapshotAhead { up_to, last });
        }
        let kept = held.snapshot.as_ref().map_or(0, |(kept, _)| *kept);
        if up_to < kept {
            debug!(kept, "an older snapshot is dropped");
            return Ok(());
        }
        held.snapshot = Some((up_to, snapshot.to_vec()));
        Ok(())
    }

    #[instrument(level = "debug", skip_all, fields(document = %document))]
    async fn trim(&self, document: DocumentId) -> Result<u64, StoreError> {
        let mut documents = self.documents()?;
        let Some(held) = documents.get_mut(&document) else {
            debug!("an unknown document has nothing to trim");
            return Ok(0);
        };
        let covered = held.covered();
        held.updates.drain(..covered);
        held.trimmed += covered as u64;
        Ok(covered as u64)
    }
}

/// What the store holds of one document: the log that was not trimmed and the latest snapshot.
#[derive(Default)]
struct Held {
    /// How many updates were trimmed: the sequence number before the first of `updates`.
    trimmed: u64,
    updates: Vec<Vec<u8>>,
    snapshot: Option<(u64, Vec<u8>)>,
}

impl Held {
    /// The sequence number of the last update.
    fn last(&self) -> u64 {
        self.trimmed + self.updates.len() as u64
    }

    /// How many of `updates` the snapshot stands for.
    fn covered(&self) -> usize {
        let up_to = self.snapshot.as_ref().map_or(0, |(up_to, _)| *up_to);
        usize::try_from(up_to.saturating_sub(self.trimmed)).unwrap_or(usize::MAX)
    }
}

/// The cause a store that was set unavailable gives.
#[derive(Debug, Error)]
enum MemoryStoreError {
    #[error(
        code = "YRS_015",
        message = "The document is briefly unavailable. Try again shortly",
        developer_message = "the memory store was set unavailable",
        status = 503,
        retryable
    )]
    SetUnavailable,
}

#[cfg(test)]
mod tests {
    use super::MemoryDocumentStore;
    use crate::{DocumentId, DocumentStore, StoreError, StoredDocument};
    use fundamental_core::Identifier as _;
    use tokio::spawn;
    use uuid::Uuid;

    fn id() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    /// The sequence numbers one caller is given for 500 appends.
    async fn appends(store: MemoryDocumentStore, caller: u8) -> Vec<u64> {
        let mut given = Vec::new();
        for _ in 0..500 {
            given.push(store.append(id(), &[caller]).await.expect("an append"));
        }
        given
    }

    #[tokio::test]
    async fn an_unknown_document_loads_empty() {
        let stored = MemoryDocumentStore::new()
            .load(id())
            .await
            .expect("no error for a document nobody wrote to");

        assert_eq!(stored, StoredDocument::default());
        let opened = stored.open(id()).expect("an empty document");
        assert_eq!(opened.state_vector(), [0]);
    }

    #[tokio::test]
    async fn a_store_set_unavailable_fails_every_call_and_keeps_nothing() {
        let store = MemoryDocumentStore::new();
        store.append(id(), &[1]).await.expect("an append");
        store.clone().set_unavailable(true);

        let failed = [
            store.append(id(), &[2]).await.map(drop),
            store.load(id()).await.map(drop),
            store.put_snapshot(id(), 1, &[3]).await,
        ]
        .map(|answer| matches!(answer, Err(StoreError::Unavailable { .. })));
        store.set_unavailable(false);

        assert_eq!(failed, [true; 3]);
        let kept = store.load(id()).await.expect("a load");
        assert_eq!(kept, StoredDocument::new(None, vec![vec![1]]));
    }

    #[tokio::test]
    async fn a_store_set_unavailable_during_a_unit_of_work_keeps_nothing_of_it() {
        let store = MemoryDocumentStore::new();
        let mut work = store.begin().await.expect("a unit of work");
        store
            .append_in(&mut work, id(), &[1])
            .await
            .expect("an append");
        store.set_unavailable(true);

        let committed = store.commit(work).await;
        store.set_unavailable(false);

        assert!(matches!(committed, Err(StoreError::Unavailable { .. })));
        let kept = store.load(id()).await.expect("a load");
        assert_eq!(kept, StoredDocument::default());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn sequence_numbers_rise_without_a_gap_when_two_callers_append_at_once() {
        let store = MemoryDocumentStore::new();
        let callers: Vec<_> = (0..2_u8)
            .map(|caller| spawn(appends(store.clone(), caller)))
            .collect();

        let mut given = Vec::new();
        for caller in callers {
            let own = caller.await.expect("a caller");
            assert!(own.is_sorted(), "one caller's numbers rise");
            given.extend(own);
        }
        given.sort_unstable();

        assert_eq!(given, (1..=1_000).collect::<Vec<u64>>());
        assert_eq!(store.load(id()).await.expect("a load").sequence(), 1_000);
    }
}
