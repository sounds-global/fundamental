//! [`DocumentIdentities`]: who the app says a principal is to the others on a document.

use crate::hub::PresenceIdentity;
use fundamental_core::AnyError;
use std::future::Future;

/// The app's answer to who a principal `P` is shown as: hand one to
/// [`DocumentHubBuilder::identities`](crate::hub::DocumentHubBuilder::identities).
///
/// A hub asks once for a connection on a document, when the connection first shows where it
/// is, and stamps every presence of that connection with the answer.
pub trait DocumentIdentities<P>: Send + Sync + 'static {
    /// The identity of `principal`.
    ///
    /// # Errors
    /// Whatever kept the app from answering; the presence is then refused and shown to nobody.
    fn identity(
        &self,
        principal: &P,
    ) -> impl Future<Output = Result<PresenceIdentity, AnyError>> + Send;
}
