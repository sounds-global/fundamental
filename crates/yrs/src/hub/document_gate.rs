//! [`DocumentGate`]: the app's own rule on every open and every update.

use crate::hub::DocumentAccess;
use crate::{DocumentId, SharedDocument};
use fundamental_core::AnyError;
use std::future::Future;

/// The app's rule on who may open a document and which updates may change it.
///
/// A hub asks `open` for every open and `update` for every update of a writer, never once for a
/// connection. An error counts as a refusal.
pub trait DocumentGate: Send + Sync + 'static {
    /// Who the app says a connection is.
    type Principal: Send + Sync + 'static;

    /// What `principal` may do with `document`: read it, also write it, or neither.
    ///
    /// # Errors
    /// Whatever kept the rule from answering; the hub treats it as [`DocumentAccess::No`].
    fn open(
        &self,
        principal: &Self::Principal,
        document: DocumentId,
    ) -> impl Future<Output = Result<DocumentAccess, AnyError>> + Send;

    /// Whether `principal` may make this one change: `before` is the document as it is and
    /// `after` a copy with the update applied. Neither can be changed through the reference,
    /// and an update over a [`DocumentLimits`](crate::hub::DocumentLimits) bound never gets
    /// here.
    ///
    /// # Errors
    /// Whatever kept the rule from answering; the hub treats it as a refusal.
    fn update(
        &self,
        principal: &Self::Principal,
        document: DocumentId,
        before: &SharedDocument,
        after: &SharedDocument,
    ) -> impl Future<Output = Result<bool, AnyError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::DocumentGate;
    use crate::hub::DocumentAccess;
    use crate::{DocumentId, SharedDocument};
    use fundamental_core::{AnyError, Identifier as _};
    use std::future::Future;
    use uuid::Uuid;

    /// Lets the owner write what does not shrink the document, and everyone else read.
    struct OwnerWrites {
        owner: &'static str,
    }

    impl DocumentGate for OwnerWrites {
        type Principal = &'static str;

        async fn open(
            &self,
            principal: &&'static str,
            _document: DocumentId,
        ) -> Result<DocumentAccess, AnyError> {
            Ok(if *principal == self.owner {
                DocumentAccess::Write
            } else {
                DocumentAccess::Read
            })
        }

        async fn update(
            &self,
            principal: &&'static str,
            _document: DocumentId,
            before: &SharedDocument,
            after: &SharedDocument,
        ) -> Result<bool, AnyError> {
            Ok(*principal == self.owner && after.snapshot().len() >= before.snapshot().len())
        }
    }

    /// What a hub does with a gate: asks it on a task of its own, so the answers must be `Send`.
    fn on_a_task<T>(asked: impl Future<Output = T> + Send) -> impl Future<Output = T> {
        asked
    }

    fn document() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    #[tokio::test]
    async fn open_answers_read_write_or_no_for_one_principal() {
        let gate = OwnerWrites { owner: "ada" };

        let owner = on_a_task(gate.open(&"ada", document())).await;
        let other = on_a_task(gate.open(&"bob", document())).await;

        assert_eq!(owner.expect("an answer"), DocumentAccess::Write);
        assert_eq!(other.expect("an answer"), DocumentAccess::Read);
    }

    #[tokio::test]
    async fn update_sees_the_document_before_and_after() {
        let gate = OwnerWrites { owner: "ada" };
        let before = SharedDocument::new(document());
        let after = SharedDocument::new(document());

        let same = on_a_task(gate.update(&"ada", document(), &before, &after)).await;
        let stranger = on_a_task(gate.update(&"bob", document(), &before, &after)).await;

        assert!(same.expect("an answer"));
        assert!(!stranger.expect("an answer"));
    }
}
