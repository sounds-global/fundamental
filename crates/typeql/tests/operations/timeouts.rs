//! The limits one transaction is opened with reach the server.

use std::time::{Duration, Instant};

use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::{BeginOptions, Query, TransactionKind, TypeqlError};
use tokio::time::sleep;

use crate::support::Person;

#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_is_ended_by_the_server_past_the_timeout_it_was_opened_with() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let pool = database.pool();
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

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_transaction_waits_for_the_schema_lock_no_longer_than_it_was_told() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let pool = database.pool();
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
