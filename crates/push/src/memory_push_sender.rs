//! A push sender held in memory, for tests.

use crate::{PushError, PushMessage, PushOutcome, PushSender, PushSubscription};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::{debug, instrument};

/// A [`PushSender`] that records what it is given and sends nothing; clones share one record.
#[derive(Debug, Clone)]
pub struct MemoryPushSender(Arc<Mutex<State>>);

#[derive(Debug)]
struct State {
    sent: Vec<(PushSubscription, PushMessage)>,
    answer: PushOutcome,
}

impl Default for MemoryPushSender {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            sent: Vec::new(),
            answer: PushOutcome::Delivered,
        })))
    }
}

impl MemoryPushSender {
    /// A sender that has sent nothing and answers [`PushOutcome::Delivered`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Answers `outcome` to every message from now on.
    pub fn set_answer(&self, outcome: PushOutcome) {
        self.state().answer = outcome;
    }

    /// Every message given to it, whatever it answered, in order.
    #[must_use]
    pub fn sent(&self) -> Vec<(PushSubscription, PushMessage)> {
        self.state().sent.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PushSender for MemoryPushSender {
    #[instrument(name = "fundamental.push.memory.send", skip(self))]
    async fn send(
        &self,
        subscription: &PushSubscription,
        message: &PushMessage,
    ) -> Result<PushOutcome, PushError> {
        let mut state = self.state();
        state.sent.push((subscription.clone(), message.clone()));
        debug!(outcome = ?state.answer, "push recorded");
        Ok(state.answer)
    }
}
