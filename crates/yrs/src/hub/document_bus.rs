//! [`DocumentBus`]: how the hubs of one store tell each other what they accepted.

use crate::DocumentId;
use fundamental_core::AnyError;
use std::future::Future;

/// One hub's end of what carries accepted updates between the hubs on one store, so people
/// connected to different hubs stay in step.
///
/// A hub publishes an update once its store has it, and gives what
/// [`next`](Self::next) answers to the connections that have the document open on it. A bus
/// brings every update to every other end that had joined when it was published, and never
/// back to the end that published it. The order does not matter: an update that arrives twice
/// or late changes nothing.
pub trait DocumentBus: Send + Sync + 'static {
    /// Carries `update` of `document` to every other hub.
    ///
    /// # Errors
    /// Whatever kept the bus from taking it; the hub logs it, and its own clients keep the
    /// update, which the store already has.
    fn publish(
        &self,
        document: DocumentId,
        update: &[u8],
    ) -> impl Future<Output = Result<(), AnyError>> + Send;

    /// Waits for the next update another hub published, with its document; `None` once the
    /// bus has closed and nothing more will come.
    fn next(&self) -> impl Future<Output = Option<(DocumentId, Vec<u8>)>> + Send;
}
