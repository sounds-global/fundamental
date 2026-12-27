//! [`LocalDocumentBus`]: a bus between the hubs of one process.

use crate::DocumentId;
use crate::hub::DocumentBus;
use fundamental_core::AnyError;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::lock::Mutex as Waiting;
use std::sync::{Arc, Mutex, PoisonError};
use tracing::{debug, instrument};

/// A [`DocumentBus`] within one process: each hub holds an end of its own, made with
/// [`new`](Self::new) for the first and [`join`](Self::join) for every other. A hub built
/// without a bus holds an end nobody else joined.
pub struct LocalDocumentBus {
    ends: Arc<Mutex<Vec<UnboundedSender<Carried>>>>,
    mine: UnboundedSender<Carried>,
    inbox: Waiting<UnboundedReceiver<Carried>>,
}

impl LocalDocumentBus {
    /// The first end of a new bus.
    #[must_use]
    pub fn new() -> Self {
        Self::joined(Arc::default())
    }

    /// Another end of the same bus, for another hub: it is brought what the others publish
    /// from now on.
    #[must_use]
    pub fn join(&self) -> Self {
        Self::joined(Arc::clone(&self.ends))
    }

    fn joined(ends: Arc<Mutex<Vec<UnboundedSender<Carried>>>>) -> Self {
        // shortcut: an end's queue has no bound, upgrade when a hub may fall behind its bus.
        let (mine, inbox) = unbounded();
        ends.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(mine.clone());
        Self {
            ends,
            mine,
            inbox: Waiting::new(inbox),
        }
    }
}

impl Default for LocalDocumentBus {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentBus for LocalDocumentBus {
    #[instrument(level = "debug", skip_all, fields(document = %document, bytes = update.len()))]
    async fn publish(&self, document: DocumentId, update: &[u8]) -> Result<(), AnyError> {
        let mut ends = self.ends.lock().unwrap_or_else(PoisonError::into_inner);
        // An end whose hub is gone takes nothing and leaves the bus.
        ends.retain(|end| {
            end.same_receiver(&self.mine) || end.unbounded_send((document, update.to_vec())).is_ok()
        });
        debug!(others = ends.len() - 1, "the update is on the bus");
        Ok(())
    }

    async fn next(&self) -> Option<(DocumentId, Vec<u8>)> {
        self.inbox.lock().await.next().await
    }
}

/// An update on its way to another hub, with its document.
type Carried = (DocumentId, Vec<u8>);

#[cfg(test)]
mod tests {
    use super::LocalDocumentBus;
    use crate::DocumentId;
    use crate::hub::DocumentBus;
    use fundamental_core::Identifier as _;
    use uuid::Uuid;

    fn document() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    #[tokio::test]
    async fn an_update_reaches_every_other_end_with_its_document() {
        let first = LocalDocumentBus::new();
        let (second, third) = (first.join(), first.join());

        first.publish(document(), &[1, 2]).await.expect("published");

        assert_eq!(second.next().await, Some((document(), vec![1, 2])));
        assert_eq!(third.next().await, Some((document(), vec![1, 2])));
    }

    #[tokio::test]
    async fn an_update_does_not_come_back_to_the_end_that_published_it() {
        let first = LocalDocumentBus::new();
        let second = first.join();
        first.publish(document(), &[1]).await.expect("published");

        second.publish(document(), &[2]).await.expect("published");

        // The first thing the first end is brought is the other's update, not its own.
        assert_eq!(first.next().await, Some((document(), vec![2])));
    }

    #[tokio::test]
    async fn an_end_is_brought_only_what_was_published_after_it_joined() {
        let first = LocalDocumentBus::new();
        let second = first.join();
        first.publish(document(), &[1]).await.expect("published");
        let late = first.join();

        second.publish(document(), &[2]).await.expect("published");

        assert_eq!(late.next().await, Some((document(), vec![2])));
    }

    #[tokio::test]
    async fn publishing_goes_on_after_another_end_is_gone() {
        let first = LocalDocumentBus::new();
        let (second, third) = (first.join(), first.join());
        drop(second);

        first.publish(document(), &[1]).await.expect("published");

        assert_eq!(third.next().await, Some((document(), vec![1])));
    }
}
