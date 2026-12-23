use fundamental_encryption::{KeyedTag, KeyringVersion};
use futures::future::join_all;
use tracing::instrument;

use crate::{LimitCounter, LimitStore};

/// How many calls the check makes at once.
const AT_ONCE: u64 = 8;

/// Runs every contract test of [`LimitStore`] on `store`, which must hold no counters.
///
/// A store that passes is left with none, so a table can be checked again.
///
/// Calls at once are polled together on the caller's task, so a store that reads first and writes
/// after is caught when it awaits between the two, as every database call does.
///
/// # Panics
///
/// When the store breaks a promise or answers an error, with a message that says which.
#[instrument(name = "fundamental.limiter.check_limit_store", skip_all)]
pub async fn check_limit_store<S: LimitStore>(store: &S) {
    counts_one_step_for_each_call(store).await;
    counts_each_counter_apart(store).await;
    counts_every_call_at_once(store).await;
    removes_every_ended_counter(store).await;
    removes_only_what_ended(store).await;
}

async fn counts_one_step_for_each_call<S: LimitStore>(store: &S) {
    let codes = counter("limit-check-codes", 1, 60);
    assert_eq!(
        count(store, &codes).await,
        1,
        "a count starts at one; the check needs a store that holds no counters"
    );
    for expected in 2..=3 {
        assert_eq!(count(store, &codes).await, expected, "each call adds one");
    }
}

async fn counts_each_counter_apart<S: LimitStore>(store: &S) {
    for (other, promise) in [
        (
            counter("limit-check-invites", 1, 60),
            "each rule has its own counter",
        ),
        (
            counter("limit-check-codes", 2, 60),
            "each subject has its own counter",
        ),
        (
            counter("limit-check-codes", 1, 120),
            "each window has its own counter",
        ),
    ] {
        assert_eq!(count(store, &other).await, 1, "{promise}");
    }
    assert_eq!(
        count(store, &counter("limit-check-codes", 1, 60)).await,
        4,
        "a counter keeps its count while others are counted"
    );
}

async fn counts_every_call_at_once<S: LimitStore>(store: &S) {
    let codes = counter("limit-check-codes", 1, 180);
    let mut counts = join_all((0..AT_ONCE).map(|_| count(store, &codes))).await;
    counts.sort_unstable();
    assert!(
        counts.iter().copied().eq(1..=AT_ONCE),
        "{AT_ONCE} calls at once must answer 1 to {AT_ONCE}, each once, but answered {counts:?}: \
         the store reads the count first and writes it after. Add one and read the new count in \
         one step, such as one `INSERT … ON CONFLICT … DO UPDATE … RETURNING` statement"
    );
}

async fn removes_every_ended_counter<S: LimitStore>(store: &S) {
    // The five counters of the tests before this one, the last window ending at 180.
    assert_eq!(
        remove_ended(store, 181, 100).await,
        5,
        "the clean-up removes every ended counter and answers how many it removed"
    );
}

async fn removes_only_what_ended<S: LimitStore>(store: &S) {
    let ended = [1, 2, 3].map(|subject| counter("limit-check-codes", subject, 60));
    let ends_at_the_moment = counter("limit-check-codes", 1, 120);
    let open = counter("limit-check-codes", 1, 180);
    for counter in ended.iter().chain([&ends_at_the_moment, &open]) {
        assert_eq!(
            count(store, counter).await,
            1,
            "a removed counter starts at one again"
        );
    }

    removes_at_most_the_given_number(store).await;
    for kept in [&ends_at_the_moment, &open] {
        assert_eq!(
            count(store, kept).await,
            2,
            "the clean-up at 120 keeps the window that ends at {}",
            kept.window_ends_at
        );
    }
    assert_eq!(
        remove_ended(store, 181, 100).await,
        2,
        "the clean-up removes the kept windows once they have ended"
    );
}

/// Takes the three counters that ended before 120.
async fn removes_at_most_the_given_number<S: LimitStore>(store: &S) {
    let removed = remove_ended(store, 120, 2).await;
    assert!(
        removed <= 2,
        "the clean-up removes at most the given number, but removed {removed} of at most 2"
    );
    assert_eq!(
        removed, 2,
        "the clean-up answers how many it removed: three had ended, and it was given 2"
    );
    assert_eq!(
        remove_ended(store, 120, 0).await,
        0,
        "the clean-up removes nothing when it is given 0, also while an ended counter is left"
    );
    for left in [1, 0] {
        assert_eq!(
            remove_ended(store, 120, 2).await,
            left,
            "the clean-up removes only windows that ended before the moment, and at most the \
             given number: {left} should have been left to remove"
        );
    }
}

fn counter(rule: &'static str, subject: u8, window_ends_at: i64) -> LimitCounter {
    LimitCounter {
        rule,
        subject: KeyedTag::from_parts(
            KeyringVersion::new(1).expect("one is not zero"),
            [subject; 32],
        ),
        window_ends_at,
    }
}

async fn count<S: LimitStore>(store: &S, counter: &LimitCounter) -> u64 {
    store.count(counter).await.expect("the store counts")
}

async fn remove_ended<S: LimitStore>(store: &S, moment: i64, at_most: u32) -> u64 {
    store
        .remove_ended(moment, at_most)
        .await
        .expect("the store removes ended counters")
}
