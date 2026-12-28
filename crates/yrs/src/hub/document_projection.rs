//! [`DocumentProjection`]: the app's function from a document to its read tables.

use crate::SharedDocument;
use crate::hub::DocumentActor;
use fundamental_core::AnyError;
use std::future::Future;
use std::time::SystemTime;

/// Turns a document into the app's own read tables, so that lists and search need not read
/// documents: hand one to
/// [`DocumentHubBuilder::projection`](crate::hub::DocumentHubBuilder::projection).
///
/// `W` is the unit of work of the hub's store
/// ([`DocumentStore::UnitOfWork`](crate::DocumentStore::UnitOfWork)) and `P` the principal of
/// its gate. A hub calls [`project`](Self::project) for each update it accepted, after the
/// gate said yes and inside the unit of work that appends the update, so the read tables and
/// the log change together or not at all. An update that was refused never reaches it.
pub trait DocumentProjection<W, P>: Send + Sync + 'static {
    /// Writes what the app keeps of `document`, as it is with the update applied, through
    /// `work`. `actor` is who made the change and `at` the time of the hub's clock.
    ///
    /// # Errors
    /// Whatever kept the app from writing; the update is then not kept, nobody is sent it and
    /// its sender is answered `refused`.
    fn project(
        &self,
        work: &mut W,
        document: &SharedDocument,
        actor: DocumentActor<'_, P>,
        at: SystemTime,
    ) -> impl Future<Output = Result<(), AnyError>> + Send;
}
