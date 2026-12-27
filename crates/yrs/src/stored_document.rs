//! What a store holds of one document.

use crate::{DocumentError, DocumentId, SharedDocument};
use std::fmt;
use tracing::instrument;

/// The latest snapshot of a document with the updates appended after it, as
/// [`DocumentStore::load`](crate::DocumentStore::load) answers. Its `Debug` shows counts, never
/// what is written in the document.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StoredDocument {
    snapshot: Option<(u64, Vec<u8>)>,
    updates: Vec<Vec<u8>>,
}

impl StoredDocument {
    /// What a store read: the snapshot with the sequence number it stands up to, if one is
    /// kept, and the updates after that sequence number in the order they were appended.
    #[must_use]
    pub fn new(snapshot: Option<(u64, Vec<u8>)>, updates: Vec<Vec<u8>>) -> Self {
        Self { snapshot, updates }
    }

    /// The snapshot, if one is kept.
    #[must_use]
    pub fn snapshot(&self) -> Option<&[u8]> {
        self.snapshot.as_ref().map(|(_, bytes)| bytes.as_slice())
    }

    /// The sequence number the snapshot stands up to: 0 when none is kept.
    #[must_use]
    pub fn snapshot_sequence(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |(up_to, _)| *up_to)
    }

    /// The updates after the snapshot, in the order they were appended.
    #[must_use]
    pub fn updates(&self) -> &[Vec<u8>] {
        &self.updates
    }

    /// The sequence number of the last update: 0 for a document nobody wrote to.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.snapshot_sequence() + self.updates.len() as u64
    }

    /// Opens the document: the snapshot, then each update after it.
    ///
    /// # Errors
    /// As [`SharedDocument::apply_update`], if the store kept bytes that are not an update.
    #[instrument(
        level = "debug",
        skip_all,
        fields(document = %id, snapshot_sequence = self.snapshot_sequence(), updates = self.updates.len())
    )]
    pub fn open(&self, id: DocumentId) -> Result<SharedDocument, DocumentError> {
        let mut document = match self.snapshot() {
            Some(snapshot) => SharedDocument::from_snapshot(id, snapshot)?,
            None => SharedDocument::new(id),
        };
        for update in &self.updates {
            document.apply_update(update)?;
        }
        Ok(document)
    }
}

impl fmt::Debug for StoredDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredDocument")
            .field("snapshot_bytes", &self.snapshot().map(<[u8]>::len))
            .field("snapshot_sequence", &self.snapshot_sequence())
            .field("updates", &self.updates.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::StoredDocument;
    use crate::{DocumentError, DocumentId};
    use fundamental_core::Identifier as _;
    use uuid::Uuid;

    fn id() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    #[test]
    fn nothing_stored_opens_as_an_empty_document() {
        let stored = StoredDocument::default();

        assert_eq!(stored.snapshot(), None);
        assert_eq!(stored.sequence(), 0);
        let opened = stored.open(id()).expect("an empty document");
        assert_eq!(opened.state_vector(), [0]);
    }

    #[test]
    fn the_sequence_counts_on_from_the_snapshot() {
        let stored = StoredDocument::new(Some((4, vec![0, 0])), vec![vec![0, 0], vec![0, 0]]);

        assert_eq!(stored.snapshot_sequence(), 4);
        assert_eq!(stored.sequence(), 6);
    }

    #[test]
    fn stored_bytes_that_are_not_an_update_are_refused() {
        let stored = StoredDocument::new(None, vec![b"words".to_vec()]);

        let refused = stored.open(id()).expect_err("not an update");

        assert!(
            matches!(refused, DocumentError::NotAnUpdate { bytes: 5, .. }),
            "{refused:?}"
        );
    }

    #[test]
    fn debug_shows_counts_and_no_content() {
        let stored = StoredDocument::new(Some((1, b"secret".to_vec())), vec![b"words".to_vec()]);

        let shown = format!("{stored:?}");

        assert_eq!(
            shown,
            "StoredDocument { snapshot_bytes: Some(6), snapshot_sequence: 1, updates: 1 }"
        );
    }
}
