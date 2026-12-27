//! A document store held in memory, for tests and previews.

use crate::{DocumentId, DocumentStore, StoreError, StoredDocument};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::{debug, instrument};

/// A [`DocumentStore`] held in memory; clones share one store, and it forgets everything when
/// the last is dropped.
#[derive(Clone, Default)]
pub struct MemoryDocumentStore {
    documents: Arc<Mutex<HashMap<DocumentId, Held>>>,
}

impl MemoryDocumentStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn documents(&self) -> MutexGuard<'_, HashMap<DocumentId, Held>> {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl DocumentStore for MemoryDocumentStore {
    #[instrument(level = "debug", skip_all, fields(document = %document, bytes = update.len()))]
    async fn append(&self, document: DocumentId, update: &[u8]) -> Result<u64, StoreError> {
        let mut documents = self.documents();
        let updates = &mut documents.entry(document).or_default().updates;
        updates.push(update.to_vec());
        Ok(updates.len() as u64)
    }

    #[instrument(level = "debug", skip_all, fields(document = %document))]
    async fn load(&self, document: DocumentId) -> Result<StoredDocument, StoreError> {
        let documents = self.documents();
        let Some(held) = documents.get(&document) else {
            debug!("an unknown document loads empty");
            return Ok(StoredDocument::default());
        };
        let covered = held.snapshot.as_ref().map_or(0, |(up_to, _)| *up_to);
        let after = usize::try_from(covered).unwrap_or(usize::MAX);
        let updates = held.updates.get(after..).unwrap_or_default().to_vec();
        Ok(StoredDocument::new(held.snapshot.clone(), updates))
    }

    #[instrument(level = "debug", skip_all, fields(document = %document, up_to, bytes = snapshot.len()))]
    async fn put_snapshot(
        &self,
        document: DocumentId,
        up_to: u64,
        snapshot: &[u8],
    ) -> Result<(), StoreError> {
        let mut documents = self.documents();
        let held = documents.entry(document).or_default();
        let last = held.updates.len() as u64;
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
}

/// What the store holds of one document: its whole log and the latest snapshot.
#[derive(Default)]
struct Held {
    updates: Vec<Vec<u8>>,
    snapshot: Option<(u64, Vec<u8>)>,
}

#[cfg(test)]
mod tests {
    use super::MemoryDocumentStore;
    use crate::{DocumentId, DocumentStore, StoredDocument};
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
