//! The limits one transaction is opened with reach the backend, which honours them.

use std::time::{Duration, Instant};

use fundamental_typeql::{BeginOptions, Query, TransactionKind, TypeqlError, TypeqlPool};
use tokio::time::sleep;

use crate::support::Person;

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it, as
/// [`entity_cases`](crate::support::entity_cases) does.
macro_rules! timeout_cases {
    ($with_pool:path) => {
        #[tokio::test(flavor = "multi_thread")]
        async fn a_transaction_is_ended_past_the_timeout_it_was_opened_with() {
            $with_pool(
                $crate::support::timeouts::a_transaction_is_ended_past_the_timeout_it_was_opened_with,
            )
            .await;
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn opening_a_transaction_waits_for_the_schema_lock_no_longer_than_it_was_told() {
            $with_pool(
                $crate::support::timeouts::opening_a_transaction_waits_for_the_schema_lock_no_longer_than_it_was_told,
            )
            .await;
        }
    };
}
pub(crate) use timeout_cases;

pub async fn a_transaction_is_ended_past_the_timeout_it_was_opened_with(pool: TypeqlPool) {
    pool.define::<Person>().await.expect("the schema");
    let count = Query::new("match $p isa person; reduce $c = count;");

    let brief = BeginOptions::new().timeout(Duration::from_millis(500));
    let limited = pool
        .begin_with_options(TransactionKind::Write, &brief)
        .await
        .expect("begun");
    let unlimited = pool.begin(TransactionKind::Write).await.expect("begun");
    sleep(Duration::from_secs(2)).await;

    let refused = limited
        .query(&count)
        .await
        .expect_err("the transaction outlived its timeout");
    assert!(
        matches!(
            refused,
            TypeqlError::Timeout { .. } | TypeqlError::Connection { .. }
        ),
        "{refused:?}"
    );
    unlimited
        .query(&count)
        .await
        .expect("a transaction opened without the limit is still open");
}

pub async fn opening_a_transaction_waits_for_the_schema_lock_no_longer_than_it_was_told(
    pool: TypeqlPool,
) {
    let schema = pool.begin(TransactionKind::Schema).await.expect("begun");

    let impatient = BeginOptions::new().schema_lock_timeout(Duration::from_millis(300));
    let asked = Instant::now();
    let refused = pool
        .begin_with_options(TransactionKind::Write, &impatient)
        .await
        .expect_err("the schema lock is held");
    let waited = asked.elapsed();

    // The server names the wait it gave up as a timeout (`TXN1`) when a write waits for a
    // schema transaction, and as the lock (`TXN2`) the other way round.
    assert!(
        matches!(
            refused,
            TypeqlError::SchemaLocked { .. } | TypeqlError::Timeout { .. }
        ),
        "{refused:?}"
    );
    assert!(
        waited >= Duration::from_millis(300) && waited < Duration::from_secs(2),
        "waited {waited:?} for a lock it was told to wait 300ms for"
    );

    // A longer limit is waited out too: the wait is the one asked for, not the server's own.
    let patient = BeginOptions::new().schema_lock_timeout(Duration::from_millis(2500));
    let asked = Instant::now();
    pool.begin_with_options(TransactionKind::Write, &patient)
        .await
        .expect_err("the schema lock is still held");
    let waited = asked.elapsed();
    assert!(
        waited >= Duration::from_millis(2500),
        "waited {waited:?} for a lock it was told to wait 2.5s for"
    );

    schema.rollback().await.expect("closed");
    pool.begin_with_options(TransactionKind::Write, &impatient)
        .await
        .expect("the lock is free again");
}
