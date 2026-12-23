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
        fields(rules = asks.len(), %now, outcome = Empty)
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
                subject: *self
                    .keys
                    .tag(&[rule.name().as_bytes(), subject.as_bytes()])
                    .as_bytes(),
                window_ends_at: rule.window_ends_at(now),
            };
            let count = self.store.count(&counter).await.map_err(|cause| {
                span.record("outcome", "store_failed");
                LimiterError::StoreFailed {
                    rule: rule.name(),
                    cause,
                }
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
}
