use crate::{PushError, PushMessage, PushOutcome, PushSubscription};
use std::future::Future;

/// Sends a message to a browser: the port an app pushes through.
///
/// The contract, which `Conformance` (feature `conformance`) checks: whatever the push service
/// answers is a [`PushOutcome`] and never an error, and any [`PushMessage`] can be sent.
pub trait PushSender: Send + Sync + 'static {
    /// Hands `message` to the push service of `subscription`, once: sending again is the caller's.
    ///
    /// # Errors
    ///
    /// A [`PushError`] when the message could not be made ready to send.
    fn send(
        &self,
        subscription: &PushSubscription,
        message: &PushMessage,
    ) -> impl Future<Output = Result<PushOutcome, PushError>> + Send;
}
