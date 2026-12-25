//! [`Telemetry`]: the spans, the metrics and the slow-query record of a pool.
//!
//! Above the backend seam, so every engine is observed the same way.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fundamental_core::Error as _;
use fundamental_db::DatabaseMetrics;
use tracing::{Instrument as _, Span, debug, warn};

use crate::query_operation::query_operation;
use crate::{
    Answer, Query, TransactionKind, TypeqlError, TypeqlResult, create_query_span,
    create_transaction_span, record_outcome,
};

/// The elapsed time above which a query is also recorded as slow, unless a pool sets its own.
///
/// `fundamental_db::MetricsConfig`'s default.
pub(crate) const DEFAULT_SLOW_AFTER: Duration = Duration::from_secs(1);

/// What a pool observes its work with, shared by the pool and its transactions.
///
/// No value bound to a query, and no text of a server refusal, reaches a span, a metric or an
/// event from here: a failure is named by its stable code alone.
#[derive(Clone)]
pub(crate) struct Telemetry {
    metrics: Option<Arc<dyn DatabaseMetrics>>,
    slow_after: Duration,
    /// The database's name, for `db.name` and the metrics' `database` label.
    database: Arc<str>,
}

impl Telemetry {
    /// Telemetry with no collector, the default slow threshold and no database name.
    pub(crate) fn new() -> Self {
        Self {
            metrics: None,
            slow_after: DEFAULT_SLOW_AFTER,
            database: Arc::from(""),
        }
    }

    pub(crate) fn set_metrics(&mut self, metrics: Arc<dyn DatabaseMetrics>) {
        self.metrics = Some(metrics);
    }

    pub(crate) const fn set_slow_after(&mut self, slow_after: Duration) {
        self.slow_after = slow_after;
    }

    pub(crate) fn set_database(&mut self, database: &str) {
        self.database = Arc::from(database);
    }

    pub(crate) const fn metrics(&self) -> Option<&Arc<dyn DatabaseMetrics>> {
        self.metrics.as_ref()
    }

    pub(crate) const fn slow_after(&self) -> Duration {
        self.slow_after
    }

    pub(crate) fn database(&self) -> &str {
        &self.database
    }

    /// Runs one query in its span, and records its duration, its outcome and, past the
    /// threshold, its text.
    pub(crate) async fn query<F>(&self, query: &Query, run: F) -> TypeqlResult<Answer>
    where
        F: Future<Output = TypeqlResult<Answer>>,
    {
        let operation = query_operation(query.body());
        let span = create_query_span(operation, &self.database);
        let started = Instant::now();
        let outcome = run.instrument(span.clone()).await;
        let elapsed = started.elapsed();
        let refusal = outcome.as_ref().err();
        self.finished(&span, operation, refusal);
        if let Some(metrics) = &self.metrics {
            metrics.record_query(operation, &self.database, elapsed, refusal.is_none());
        }
        if elapsed > self.slow_after {
            self.slow(operation, query, elapsed, refusal);
        }
        outcome
    }

    /// Runs a transaction's `begin`, `commit` or `rollback` in its span.
    pub(crate) async fn step<T, F>(&self, operation: &'static str, run: F) -> TypeqlResult<T>
    where
        F: Future<Output = TypeqlResult<T>>,
    {
        let span = create_transaction_span(operation, &self.database);
        let outcome = run.instrument(span.clone()).await;
        self.finished(&span, operation, outcome.as_ref().err());
        outcome
    }

    /// A transaction of `kind` was opened. A read transaction is not counted: it has nothing
    /// to commit or to roll back, and is only ever closed.
    pub(crate) fn began(&self, kind: TransactionKind) {
        if let (Some(metrics), false) = (&self.metrics, kind == TransactionKind::Read) {
            metrics.record_transaction_start();
        }
    }

    /// A transaction of `kind`, open for `open_for`, ended committed or rolled back.
    pub(crate) fn ended(&self, kind: TransactionKind, committed: bool, open_for: Duration) {
        if let (Some(metrics), false) = (&self.metrics, kind == TransactionKind::Read) {
            metrics.record_transaction(committed, open_for);
        }
    }

    /// A transaction is run again after a refusal under the server's `code`.
    pub(crate) fn retried(&self, code: &str) {
        if let Some(metrics) = &self.metrics {
            metrics.record_retry(code);
        }
    }

    /// The reruns were spent on refusals under the server's `code`.
    pub(crate) fn retries_spent(&self, code: &str) {
        if let Some(metrics) = &self.metrics {
            metrics.record_retry_exhausted(code);
        }
    }

    /// Writes the outcome on `span`, and names a refusal by its codes.
    fn finished(&self, span: &Span, operation: &'static str, refusal: Option<&TypeqlError>) {
        let Some(refusal) = refusal else {
            record_outcome(span, true, None);
            return;
        };
        let code = refusal.error_code();
        record_outcome(span, false, Some(code));
        debug!(
            parent: span,
            operation,
            code,
            server_code = refusal.server_code(),
            retryable = refusal.is_retryable(),
            "TypeDB refused the operation"
        );
        if let Some(metrics) = &self.metrics {
            metrics.record_error(operation, code);
        }
    }

    /// Records a query that outlived the threshold: its text as it was sent, which names the
    /// variables values were bound to and never the values.
    fn slow(
        &self,
        operation: &'static str,
        query: &Query,
        elapsed: Duration,
        refusal: Option<&TypeqlError>,
    ) {
        if let Some(metrics) = &self.metrics {
            metrics.record_slow_query(operation, &self.database, elapsed);
        }
        warn!(
            operation,
            database = %self.database,
            duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
            threshold_ms = u64::try_from(self.slow_after.as_millis()).unwrap_or(u64::MAX),
            outcome = refusal.map_or("ok", |refusal| refusal.error_code()),
            bound = query.bindings().len(),
            query = query.to_typeql(),
            "slow TypeQL query"
        );
    }
}

impl std::fmt::Debug for Telemetry {
    /// The collector is not `Debug`; whether one is attached is what is printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Telemetry")
            .field("database", &self.database)
            .field("slow_after", &self.slow_after)
            .field("has_metrics", &self.metrics.is_some())
            .finish()
    }
}
