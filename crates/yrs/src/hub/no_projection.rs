//! [`NoProjection`]: the projection of a hub that was given none.

use crate::SharedDocument;
use crate::hub::{DocumentActor, DocumentProjection};
use fundamental_core::AnyError;
use std::time::SystemTime;

/// Projects nothing: what a hub does until
/// [`DocumentHubBuilder::projection`](crate::hub::DocumentHubBuilder::projection) is set.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoProjection;

impl<W: Send, P: Send + Sync> DocumentProjection<W, P> for NoProjection {
    async fn project(
        &self,
        _work: &mut W,
        _document: &SharedDocument,
        _actor: DocumentActor<'_, P>,
        _at: SystemTime,
    ) -> Result<(), AnyError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::NoProjection;
    use crate::hub::{DocumentActor, DocumentProjection as _};
    use crate::{DocumentId, SharedDocument};
    use fundamental_core::Identifier as _;
    use std::time::SystemTime;
    use uuid::Uuid;

    #[tokio::test]
    async fn every_document_is_taken_and_nothing_is_written() {
        let document = SharedDocument::new(DocumentId::from_inner(Uuid::nil()));
        let mut work = Vec::<u8>::new();

        let projected = NoProjection
            .project(
                &mut work,
                &document,
                DocumentActor::Principal(&"ada"),
                SystemTime::UNIX_EPOCH,
            )
            .await;

        assert!(projected.is_ok());
        assert!(work.is_empty());
    }
}
