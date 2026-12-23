use std::collections::HashMap;
use std::sync::Mutex;

use fundamental_core::AnyError;
use tracing::warn;

use crate::{LimitCounter, LimitStore};

/// The counters held in memory, for tests and for an app with one process.
///
/// A restart forgets every count, and a counter is kept after its window has ended.
// shortcut: ended windows are never removed, so memory grows; until the port gains its clean-up (#434)
#[derive(Debug, Default)]
pub struct MemoryLimitStore {
    counts: Mutex<HashMap<LimitCounter, u64>>,
}

impl LimitStore for MemoryLimitStore {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        // One statement under the lock cannot leave the map half-written, so a poisoned one is sound.
        let mut counts = self.counts.lock().unwrap_or_else(|poisoned| {
            warn!(
                rule = counter.rule,
                window_ends_at = counter.window_ends_at,
                "limit counters were poisoned by a panic; recovering their counts"
            );
            self.counts.clear_poison();
            poisoned.into_inner()
        });
        let count = counts.entry(*counter).or_default();
        *count = count.saturating_add(1);
        Ok(*count)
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
