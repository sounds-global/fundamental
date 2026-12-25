//! What a pool records of its work is recorded above the backend seam: here over an engine
//! written in this file, which answers by the text it is sent and names no driver.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use fundamental_core::Error as _;
use fundamental_core::model::typeql::Value;
use fundamental_typeql::{
    Answer, Backend, BackendTransaction, BeginOptions, ConflictRetry, PrometheusMetrics, Query,
    TransactionKind, TypeqlError, TypeqlMetrics, TypeqlPool, TypeqlResult,
};
use tracing_test::traced_test;

/// The address the tests bind, and the server's account of a refusal quotes.
const ADDRESS: &str = "ada@example.org";

/// An engine that refuses what its counters say, and otherwise answers `Done`.
#[derive(Default)]
struct Engine {
    /// How many begins are still refused for the schema lock.
    locked: AtomicU32,
    /// How many commits are still refused as a conflict.
    conflicts: Arc<AtomicU32>,
}

struct EngineTransaction {
    conflicts: Arc<AtomicU32>,
}

/// One fewer of `counter` if any are left.
fn take(counter: &AtomicU32) -> bool {
    counter
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
            left.checked_sub(1)
        })
        .is_ok()
}

#[async_trait]
impl Backend for Engine {
    async fn begin(
        &self,
        _kind: TransactionKind,
        _options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        if take(&self.locked) {
            return Err(TypeqlError::from_server_codes(["TXN2"], "schema lock held"));
        }
        Ok(Box::new(EngineTransaction {
            conflicts: Arc::clone(&self.conflicts),
        }))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        Ok(())
    }

    async fn schema(&self) -> TypeqlResult<String> {
        Ok(String::new())
    }
}

#[async_trait]
impl BackendTransaction for EngineTransaction {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        if query.body().contains("$taken") {
            let account = format!("the key `{ADDRESS}` of person-email is taken");
            return Err(TypeqlError::from_server_codes(["QEX8", "CNT9"], account));
        }
        Ok(Answer::Done)
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        if take(&self.conflicts) {
            return Err(TypeqlError::from_server_codes(["STC2"], "conflict"));
        }
        Ok(())
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        Ok(())
    }
}

/// A pool on `engine`, named `library`, that reruns twice with next to no wait.
fn pool_on(engine: Engine) -> TypeqlPool {
    let quick = ConflictRetry::new()
        .max_retries(2)
        .base_delay(Duration::from_millis(1));
    TypeqlPool::from_backend(engine)
        .with_retry(quick)
        .with_database_name("library")
}

/// A pool on `engine` that exports to a Prometheus collector of its own.
fn exporting(engine: Engine) -> (TypeqlPool, Arc<PrometheusMetrics>) {
    let metrics = Arc::new(PrometheusMetrics::new("probe").expect("the collector registers"));
    (pool_on(engine).with_metrics(metrics.clone()), metrics)
}

fn insert() -> Query {
    Query::new("insert $p isa person, has person-email == $email;")
        .bind("email", Value::String(ADDRESS.to_owned()))
}

fn taken() -> Query {
    Query::new("insert $taken isa person, has person-email == $email;")
        .bind("email", Value::String(ADDRESS.to_owned()))
}

async fn write(pool: &TypeqlPool, query: Query) -> TypeqlResult<()> {
    pool.transaction(async |tx| tx.query(&query).await.map(|_| ()))
        .await
}

/// Whether the logged refusal among `lines` holds every one of `parts`.
fn refusal_with(lines: &[&str], parts: &[&str]) -> Result<(), String> {
    let refused = lines
        .iter()
        .find(|line| line.contains("TypeDB refused the operation"))
        .ok_or("no refusal was logged")?;
    match parts.iter().find(|part| !refused.contains(**part)) {
        Some(part) => Err(format!("no `{part}` in: {refused}")),
        None => Ok(()),
    }
}

#[track_caller]
fn assert_exported(metrics: &PrometheusMetrics, series: &str) {
    let output = metrics.encode().expect("the registry encodes");
    assert!(
        output.lines().any(|line| line == series),
        "no `{series}` in:\n{output}"
    );
}

#[tokio::test]
async fn a_committed_write_is_counted_by_its_kind_on_its_database() {
    let (pool, metrics) = exporting(Engine::default());

    write(&pool, insert()).await.expect("committed");

    assert_exported(
        &metrics,
        r#"probe_typeql_queries_total{database="library",operation="insert"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_transactions_total 1");
    assert_exported(&metrics, "probe_typeql_transactions_committed_total 1");
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 0");
    assert_exported(
        &metrics,
        r#"probe_typeql_transaction_duration_seconds_count{outcome="committed"} 1"#,
    );
}

#[tokio::test]
async fn a_read_is_a_query_and_no_transaction_to_count() {
    let (pool, metrics) = exporting(Engine::default());

    let tx = pool.begin(TransactionKind::Read).await.expect("begun");
    tx.query(&Query::new("match $p isa person; reduce $c = count;"))
        .await
        .expect("answered");
    tx.rollback().await.expect("closed");

    assert_exported(
        &metrics,
        r#"probe_typeql_queries_total{database="library",operation="reduce"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_transactions_total 0");
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 0");
}

#[tokio::test]
async fn a_transaction_dropped_before_its_end_is_counted_as_rolled_back() {
    let (pool, metrics) = exporting(Engine::default());

    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    tx.query(&insert()).await.expect("written");
    drop(tx);

    assert_exported(&metrics, "probe_typeql_transactions_total 1");
    assert_exported(&metrics, "probe_typeql_transactions_committed_total 0");
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 1");
    assert_exported(
        &metrics,
        r#"probe_typeql_transaction_duration_seconds_count{outcome="rolled_back"} 1"#,
    );
}

#[tokio::test]
async fn a_transaction_whose_commit_is_abandoned_is_counted_as_rolled_back() {
    let (pool, metrics) = exporting(Engine::default());

    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    drop(tx.commit());

    assert_exported(&metrics, "probe_typeql_transactions_total 1");
    assert_exported(&metrics, "probe_typeql_transactions_committed_total 0");
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 1");
}

#[tokio::test]
async fn a_refused_query_is_counted_under_the_code_of_its_error() {
    let (pool, metrics) = exporting(Engine::default());

    let refused = write(&pool, taken()).await.expect_err("the key is taken");

    assert_eq!(refused.error_code(), "TYPEQL_001");
    assert_exported(
        &metrics,
        r#"probe_typeql_query_errors_total{database="library",operation="insert"} 1"#,
    );
    assert_exported(
        &metrics,
        r#"probe_typeql_errors_total{code="TYPEQL_001",operation="insert"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 1");
    let output = metrics.encode().expect("the registry encodes");
    assert!(!output.contains(ADDRESS), "{output}");
}

#[tokio::test]
async fn a_conflict_that_is_run_again_is_counted_once_as_a_retry_and_once_as_a_conflict() {
    let engine = Engine::default();
    engine.conflicts.store(1, Ordering::SeqCst);
    let (pool, metrics) = exporting(engine);

    write(&pool, insert())
        .await
        .expect("committed on the rerun");

    assert_exported(
        &metrics,
        r#"probe_typeql_retry_attempts_total{code="STC2"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_conflicts_total 1");
    assert_exported(
        &metrics,
        r#"probe_typeql_errors_total{code="TYPEQL_005",operation="commit"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_transactions_total 2");
    assert_exported(&metrics, "probe_typeql_transactions_committed_total 1");
    assert_exported(&metrics, "probe_typeql_transactions_rolled_back_total 1");
}

#[tokio::test]
async fn reruns_that_are_spent_are_counted_once_and_not_per_attempt() {
    let engine = Engine::default();
    engine.conflicts.store(10, Ordering::SeqCst);
    let (pool, metrics) = exporting(engine);

    let refused = write(&pool, insert()).await.expect_err("spent");

    assert!(refused.is_conflict());
    assert_exported(
        &metrics,
        r#"probe_typeql_retry_attempts_total{code="STC2"} 2"#,
    );
    assert_exported(
        &metrics,
        r#"probe_typeql_retry_budget_exhausted_total{code="STC2"} 1"#,
    );
}

#[tokio::test]
async fn a_begin_that_waits_out_the_schema_lock_is_a_retry_under_its_own_code() {
    let engine = Engine::default();
    engine.locked.store(1, Ordering::SeqCst);
    let (pool, metrics) = exporting(engine);

    write(&pool, insert()).await.expect("begun on the rerun");

    assert_exported(
        &metrics,
        r#"probe_typeql_retry_attempts_total{code="TXN2"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_conflicts_total 0");
    assert_exported(
        &metrics,
        r#"probe_typeql_errors_total{code="TYPEQL_007",operation="begin"} 1"#,
    );
    assert_exported(&metrics, "probe_typeql_transactions_total 1");
}

#[tokio::test]
async fn a_pool_with_no_collector_runs_the_same() {
    let pool = pool_on(Engine::default());
    assert!(pool.metrics().is_none());
    assert_eq!(pool.database_name(), "library");
    assert_eq!(pool.slow_query_threshold(), Duration::from_secs(1));

    write(&pool, insert()).await.expect("committed");
    write(&pool, taken()).await.expect_err("the key is taken");
}

#[tokio::test]
#[traced_test]
async fn a_slow_query_is_logged_with_its_text_and_never_its_bound_values() {
    let metrics = Arc::new(TypeqlMetrics::new());
    let pool = pool_on(Engine::default())
        .with_slow_query_threshold(Duration::ZERO)
        .with_metrics(metrics.clone());

    write(&pool, insert()).await.expect("committed");

    assert_eq!(metrics.snapshot().slow_queries, 1);
    assert!(logs_contain("slow TypeQL query"));
    // One line: the text is a quoted field, its line break escaped.
    assert!(logs_contain(
        r#"query="given $email: string;\ninsert $p isa person, has person-email == $email;""#
    ));
    assert!(logs_contain("outcome=\"ok\""));
    assert!(logs_contain("duration_ms="));
    assert!(logs_contain("threshold_ms=0"));
    assert!(!logs_contain(ADDRESS));
}

#[tokio::test]
#[traced_test]
async fn a_slow_query_that_was_refused_is_logged_with_its_error_code() {
    let pool = pool_on(Engine::default()).with_slow_query_threshold(Duration::ZERO);

    write(&pool, taken()).await.expect_err("the key is taken");

    assert!(logs_contain("slow TypeQL query"));
    assert!(logs_contain("outcome=\"TYPEQL_001\""));
}

#[tokio::test]
#[traced_test]
async fn a_query_under_the_threshold_is_not_logged_as_slow() {
    let metrics = Arc::new(TypeqlMetrics::new());
    let pool = pool_on(Engine::default()).with_metrics(metrics.clone());

    write(&pool, insert()).await.expect("committed");

    assert_eq!(metrics.snapshot().slow_queries, 0);
    assert_eq!(metrics.snapshot().queries_total, 1);
    assert!(!logs_contain("slow TypeQL query"));
}

#[tokio::test]
#[traced_test]
async fn the_servers_account_of_a_refusal_is_logged_at_trace_and_nowhere_above() {
    let pool = pool_on(Engine::default()).with_slow_query_threshold(Duration::ZERO);

    let refused = write(&pool, taken()).await.expect_err("the key is taken");

    assert!(
        refused
            .server_detail()
            .is_some_and(|account| account.contains(ADDRESS)),
        "the account stays readable in code: {refused:?}"
    );
    assert!(!refused.to_string().contains(ADDRESS));
    assert!(!refused.display_message().contains(ADDRESS));
    logs_assert(|lines: &[&str]| {
        let quoting: Vec<&&str> = lines.iter().filter(|line| line.contains(ADDRESS)).collect();
        if quoting.is_empty() {
            return Err("the trace event that carries the account was not captured".to_owned());
        }
        match quoting.iter().find(|line| !line.contains("TRACE")) {
            Some(line) => Err(format!("the value is logged above trace: {line}")),
            None => Ok(()),
        }
    });
}

#[tokio::test]
#[traced_test]
async fn a_refusal_is_logged_by_its_codes_in_the_span_of_its_operation() {
    let pool = pool_on(Engine::default());

    write(&pool, taken()).await.expect_err("the key is taken");

    logs_assert(|lines: &[&str]| {
        refusal_with(
            lines,
            &[
                "DEBUG",
                "db.typeql{",
                "db.system=\"typedb\"",
                "db.operation=insert",
                "db.name=library",
                "code=\"TYPEQL_001\"",
                "server_code=\"CNT9\"",
            ],
        )
    });
}

#[tokio::test]
#[traced_test]
async fn a_refused_commit_is_logged_in_a_transaction_span() {
    let engine = Engine::default();
    engine.conflicts.store(1, Ordering::SeqCst);
    let pool = pool_on(engine);

    write(&pool, insert())
        .await
        .expect("committed on the rerun");

    logs_assert(|lines: &[&str]| {
        refusal_with(
            lines,
            &[
                "db.typeql.transaction{",
                "db.operation=commit",
                "code=\"TYPEQL_005\"",
                "server_code=\"STC2\"",
                "retryable=true",
            ],
        )
    });
}
