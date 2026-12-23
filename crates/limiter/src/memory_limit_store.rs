use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use fundamental_core::AnyError;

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
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = counts.entry(*counter).or_default();
        *count = count.saturating_add(1);
        Ok(*count)
    }
}
