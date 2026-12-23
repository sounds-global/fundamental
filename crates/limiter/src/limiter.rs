use chrono::{DateTime, Utc};
use fundamental_encryption::Keyring;
use tracing::field::Empty;
use tracing::{Span, debug, instrument};

use crate::{LimitAnswer, LimitCounter, LimitRule, LimitStore, LimitSubjectKey, LimiterError};

/// Answers whether an action may go ahead, by rules counted in a [`LimitStore`].
#[derive(Debug)]
pub struct Limiter<S> {
    store: S,
    keys: Keyring<LimitSubjectKey>,
}

impl<S: LimitStore> Limiter<S> {
    /// A limiter counting in `store`, with subjects digested under `keys`.
    ///
    /// A [`Keyring`] holds only whole 256-bit keys, so an empty or short key never gets here.
    #[must_use]
    pub fn new(store: S, keys: Keyring<LimitSubjectKey>) -> Self {
        Self { store, keys }
    }

    /// Counts one call at `now` for each rule's subject, and answers whether all of them allow it.
    ///
    /// Every rule is counted, also after one refuses, and a refused call counts too.
    ///
    /// # Errors
    ///
    /// [`LimiterError::NoRules`] when `asks` is empty, and [`LimiterError::StoreFailed`] when the
    /// store did not count: never take either as allowed. The rules before the failed one stay
    /// counted.
    #[instrument(
        name = "fundamental.limiter.ask",
        skip_all,
        fields(rules = asks.len(), %now, outcome = Empty),
        err(Debug)
    )]
    pub async fn ask(
        &self,
        asks: &[(&LimitRule, &str)],
        now: DateTime<Utc>,
    ) -> Result<LimitAnswer, LimiterError> {
        let span = Span::current();
        if asks.is_empty() {
            span.record("outcome", "no_rules");
            return Err(LimiterError::NoRules);
        }
        let now = now.timestamp();
        let mut refused = false;
        let mut retry_after_secs = 0;
        for (rule, subject) in asks {
            let counter = LimitCounter {
                rule: rule.name(),
                subject: self.keys.tag(&[rule.name().as_bytes(), subject.as_bytes()]),
                window_ends_at: rule.window_ends_at(now),
            };
            let count = self.count(&counter).await.inspect_err(|_| {
                span.record("outcome", "store_failed");
            })?;
            debug!(
                rule = rule.name(),
                count,
                highest = rule.highest(),
                window_ends_at = counter.window_ends_at,
                "limit counted"
            );
            refused |= count > rule.highest();
            // A rule this call has just filled allows it, but would refuse the next one.
            if count >= rule.highest() {
                retry_after_secs = retry_after_secs.max(counter.window_ends_at.abs_diff(now));
            }
        }
        let answer = if refused {
            span.record("outcome", "refused");
            LimitAnswer::Refused { retry_after_secs }
        } else {
            span.record("outcome", "allowed");
            LimitAnswer::Allowed
        };
        debug!(?answer, "limit answered");
        Ok(answer)
    }

    /// Removes counters whose window ended before `moment`, at most `at_most` of them, and answers
    /// how many it removed.
    ///
    /// An answer below `at_most` means none are left.
    ///
    /// # Errors
    ///
    /// [`LimiterError::CleanUpFailed`] when the store could not remove them.
    #[instrument(
        name = "fundamental.limiter.remove_ended",
        skip_all,
        fields(%moment, at_most = at_most),
        err(Debug)
    )]
    pub async fn remove_ended(
        &self,
        moment: DateTime<Utc>,
        at_most: u32,
    ) -> Result<u64, LimiterError> {
        let removed = self
            .store
            .remove_ended(moment.timestamp(), at_most)
            .await
            .map_err(|cause| LimiterError::CleanUpFailed { cause })?;
        debug!(removed, "ended limit counters removed");
        Ok(removed)
    }

    /// The store's one step, in a span that covers every app's store; `ask` logs its error.
    #[instrument(
        name = "fundamental.limiter.count",
        skip_all,
        fields(rule = counter.rule, window_ends_at = counter.window_ends_at)
    )]
    async fn count(&self, counter: &LimitCounter) -> Result<u64, LimiterError> {
        self.store
            .count(counter)
            .await
            .map_err(|cause| LimiterError::StoreFailed {
                rule: counter.rule,
                cause,
            })
    }
}
