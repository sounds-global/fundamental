use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use fundamental_core::AnyError;
use tracing::{debug, warn};

use crate::{LimitCounter, LimitStore};

/// The counters held in memory, for tests and for an app with one process.
///
/// A restart forgets every count. A counter stays after its window has ended until
/// [`remove_ended`](LimitStore::remove_ended) takes it, so call that from time to time.
#[derive(Debug, Default)]
pub struct MemoryLimitStore {
    counts: Mutex<HashMap<LimitCounter, u64>>,
}

impl LimitStore for MemoryLimitStore {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        let mut counts = self.locked();
        let count = counts.entry(*counter).or_default();
        *count = count.saturating_add(1);
        Ok(*count)
    }

    async fn remove_ended(&self, moment: i64, at_most: u32) -> Result<u64, AnyError> {
        let mut left = at_most;
        self.locked().retain(|counter, _| {
            let goes = left > 0 && counter.window_ends_at < moment;
            left -= u32::from(goes);
            !goes
        });
        let removed = u64::from(at_most - left);
        debug!(moment, at_most, removed, "ended limit counters removed");
        Ok(removed)
    }
}

impl MemoryLimitStore {
    fn locked(&self) -> MutexGuard<'_, HashMap<LimitCounter, u64>> {
        // No step under the lock can leave the map half-written, so a poisoned one is sound.
        self.counts.lock().unwrap_or_else(|poisoned| {
            warn!("limit counters were poisoned by a panic; recovering their counts");
            self.counts.clear_poison();
            poisoned.into_inner()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use fundamental_encryption::{KeyedTag, KeyringVersion};
    use tracing_test::traced_test;

    use super::*;

    #[traced_test]
    #[tokio::test]
    async fn a_poisoned_lock_keeps_its_counts_and_is_logged() {
        let store = MemoryLimitStore::default();
        let version = KeyringVersion::new(1).expect("a non-zero version");
        let counter = LimitCounter {
            rule: "codes",
            subject: KeyedTag::from_parts(version, [7; 32]),
            window_ends_at: 60,
        };
        assert_eq!(store.count(&counter).await.expect("counted"), 1);
        let poison = || {
            let _held = store.counts.lock();
            panic!("while holding the lock");
        };
        thread::scope(|scope| assert!(scope.spawn(poison).join().is_err()));

        assert_eq!(store.count(&counter).await.expect("counted"), 2);
        assert!(logs_contain("limit counters were poisoned by a panic"));
        assert!(!store.counts.is_poisoned(), "one panic is logged once");
    }
}
