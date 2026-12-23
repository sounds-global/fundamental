//! The contract tests pass a sound store and refuse one that breaks a promise, saying which.

use std::collections::HashMap;
use std::sync::Mutex;

use fundamental_core::AnyError;
use fundamental_encryption::KeyedTag;
use fundamental_limiter::{LimitCounter, LimitStore, MemoryLimitStore, check_limit_store};
use fundamental_macros::Error;
use tokio::task::yield_now;

/// The in-memory store with one promise broken: what it is asked or what it answers is changed.
struct Faulty {
    inner: MemoryLimitStore,
    counter: fn(LimitCounter) -> LimitCounter,
    count: fn(u64) -> u64,
    removal: fn(i64, u32) -> (i64, u32),
    removed: fn(u64) -> u64,
}

impl Default for Faulty {
    fn default() -> Self {
        Self {
            inner: MemoryLimitStore::default(),
            counter: |counter| counter,
            count: |count| count,
            removal: |moment, at_most| (moment, at_most),
            removed: |removed| removed,
        }
    }
}

impl LimitStore for Faulty {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        let count = self.inner.count(&(self.counter)(*counter)).await?;
        Ok((self.count)(count))
    }

    async fn remove_ended(&self, moment: i64, at_most: u32) -> Result<u64, AnyError> {
        let (moment, at_most) = (self.removal)(moment, at_most);
        let removed = self.inner.remove_ended(moment, at_most).await?;
        Ok((self.removed)(removed))
    }
}

/// A store that reads the count, waits as a database call does, and writes it after.
#[derive(Default)]
struct ReadsFirst(Mutex<HashMap<LimitCounter, u64>>);

impl LimitStore for ReadsFirst {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        let read = self.0.lock().expect("sound").get(counter).copied();
        yield_now().await;
        let count = read.unwrap_or(0) + 1;
        self.0.lock().expect("sound").insert(*counter, count);
        Ok(count)
    }

    async fn remove_ended(&self, _moment: i64, _at_most: u32) -> Result<u64, AnyError> {
        Ok(0)
    }
}

#[derive(Debug, Error)]
enum AppError {
    #[error(code = "APP_001", message = "The table is gone", status = 500)]
    TableGone,
}

struct FailsToCount;

impl LimitStore for FailsToCount {
    async fn count(&self, _counter: &LimitCounter) -> Result<u64, AnyError> {
        Err(AppError::TableGone.into())
    }

    async fn remove_ended(&self, _moment: i64, _at_most: u32) -> Result<u64, AnyError> {
        Ok(0)
    }
}

#[derive(Default)]
struct FailsToRemove(MemoryLimitStore);

impl LimitStore for FailsToRemove {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        self.0.count(counter).await
    }

    async fn remove_ended(&self, _moment: i64, _at_most: u32) -> Result<u64, AnyError> {
        Err(AppError::TableGone.into())
    }
}

#[tokio::test]
async fn the_in_memory_store_passes_and_is_left_empty() {
    let store = MemoryLimitStore::default();
    check_limit_store(&store).await;
    let left = store.remove_ended(i64::MAX, u32::MAX).await;
    assert_eq!(left.expect("removed"), 0);
}

#[tokio::test]
#[should_panic(expected = "reads the count first and writes it after")]
async fn a_store_that_reads_first_and_writes_after_fails() {
    check_limit_store(&ReadsFirst::default()).await;
}

#[tokio::test]
#[should_panic(expected = "a count starts at one")]
async fn a_store_that_starts_at_zero_fails() {
    let store = Faulty {
        count: |count| count - 1,
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "each call adds one")]
async fn a_store_that_adds_two_fails() {
    let store = Faulty {
        count: |count| count * 2 - 1,
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "each rule has its own counter")]
async fn a_store_that_mixes_rules_fails() {
    let store = Faulty {
        counter: |counter| LimitCounter {
            rule: "any",
            ..counter
        },
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "each subject has its own counter")]
async fn a_store_that_mixes_subjects_fails() {
    let store = Faulty {
        counter: |counter| LimitCounter {
            subject: KeyedTag::from_parts(counter.subject.version(), [0; 32]),
            ..counter
        },
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "each window has its own counter")]
async fn a_store_that_mixes_windows_fails() {
    let store = Faulty {
        counter: |counter| LimitCounter {
            window_ends_at: 0,
            ..counter
        },
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "removes at most the given number")]
async fn a_clean_up_that_ignores_the_number_fails() {
    let store = Faulty {
        removal: |moment, _| (moment, u32::MAX),
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "removes nothing when it is given 0")]
async fn a_clean_up_that_takes_one_when_given_zero_fails() {
    let store = Faulty {
        removal: |moment, at_most| (moment, at_most.max(1)),
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "the store counts")]
async fn a_store_whose_count_errors_fails() {
    check_limit_store(&FailsToCount).await;
}

#[tokio::test]
#[should_panic(expected = "the store removes ended counters")]
async fn a_store_whose_clean_up_errors_fails() {
    check_limit_store(&FailsToRemove::default()).await;
}

#[tokio::test]
#[should_panic(expected = "ended before the moment")]
async fn a_clean_up_that_takes_the_window_ending_at_the_moment_fails() {
    let store = Faulty {
        removal: |moment, at_most| (moment + 1, at_most),
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}

#[tokio::test]
#[should_panic(expected = "answers how many it removed")]
async fn a_clean_up_that_answers_nothing_removed_fails() {
    let store = Faulty {
        removed: |_| 0,
        ..Faulty::default()
    };
    check_limit_store(&store).await;
}
