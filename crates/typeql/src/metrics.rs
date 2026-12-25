//! [`TypeqlMetrics`]: TypeDB operations counted in memory.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fundamental_db::{DatabaseMetrics, LatencyHistogram, MetricsSnapshot, PercentileSnapshot};

/// A collector that counts TypeDB operations in memory, for a test or a status page.
///
/// Attach it with [`TypeqlPool::with_metrics`](crate::TypeqlPool::with_metrics) or
/// [`TypeqlConnections::with_metrics`](crate::TypeqlConnections::with_metrics); for a scrape,
/// attach a [`PrometheusMetrics`](crate::PrometheusMetrics) instead.
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_db::DatabaseMetrics;
/// use fundamental_typeql::TypeqlMetrics;
///
/// let metrics = TypeqlMetrics::new();
/// metrics.record_query("insert", "library", Duration::from_millis(3), true);
/// metrics.record_query("match", "library", Duration::from_millis(1), false);
///
/// let snapshot = metrics.snapshot();
/// assert_eq!(snapshot.queries_total, 2);
/// assert_eq!(snapshot.queries_failed, 1);
/// ```
#[derive(Default)]
pub struct TypeqlMetrics {
    queries_total: AtomicU64,
    queries_failed: AtomicU64,
    slow_queries: AtomicU64,
    total_query_time_us: AtomicU64,
    transactions_total: AtomicU64,
    transactions_committed: AtomicU64,
    transactions_rolled_back: AtomicU64,
    conflicts: AtomicU64,
    retry_attempts: AtomicU64,
    retries_exhausted: AtomicU64,
    errors: AtomicU64,
    query_latency: LatencyHistogram,
}

impl TypeqlMetrics {
    /// A collector with every count at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The counts every engine's collector reports. A conflict that was run again is counted
    /// under `serialization_conflicts`; the connection counts stay zero, as the driver
    /// multiplexes one connection.
    #[must_use]
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            queries_total: self.queries_total.load(Ordering::Relaxed),
            queries_failed: self.queries_failed.load(Ordering::Relaxed),
            slow_queries: self.slow_queries.load(Ordering::Relaxed),
            total_query_time_us: self.total_query_time_us.load(Ordering::Relaxed),
            transactions_total: self.transactions_total.load(Ordering::Relaxed),
            transactions_committed: self.transactions_committed.load(Ordering::Relaxed),
            serialization_conflicts: self.conflicts.load(Ordering::Relaxed),
            connection_acquires: 0,
            connection_timeouts: 0,
        }
    }

    /// The query latency percentiles.
    #[must_use]
    pub fn query_percentiles(&self) -> PercentileSnapshot {
        self.query_latency.snapshot()
    }

    /// How many write transactions ended without committing.
    #[must_use]
    pub fn transactions_rolled_back(&self) -> u64 {
        self.transactions_rolled_back.load(Ordering::Relaxed)
    }

    /// How many times a transaction was run again.
    #[must_use]
    pub fn retry_attempts(&self) -> u64 {
        self.retry_attempts.load(Ordering::Relaxed)
    }

    /// How many transactions spent every rerun without committing.
    #[must_use]
    pub fn retries_exhausted(&self) -> u64 {
        self.retries_exhausted.load(Ordering::Relaxed)
    }

    /// How many operations failed: queries, and the begins, commits and rollbacks of
    /// transactions.
    #[must_use]
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }
}

impl DatabaseMetrics for TypeqlMetrics {
    fn record_query(&self, _operation: &str, _table: &str, duration: Duration, success: bool) {
        self.queries_total.fetch_add(1, Ordering::Relaxed);
        let micros = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        self.total_query_time_us
            .fetch_add(micros, Ordering::Relaxed);
        self.query_latency.record(duration);
        if !success {
            self.queries_failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn record_connection_acquire(&self, _duration: Duration, _success: bool) {
        // The driver multiplexes one connection: nothing is acquired.
    }

    fn record_slow_query(&self, _operation: &str, _table: &str, _duration: Duration) {
        // Counted only: the pool logs the slow query itself, with its text.
        self.slow_queries.fetch_add(1, Ordering::Relaxed);
    }

    fn record_transaction(&self, committed: bool, _duration: Duration) {
        let ended = if committed {
            &self.transactions_committed
        } else {
            &self.transactions_rolled_back
        };
        ended.fetch_add(1, Ordering::Relaxed);
    }

    fn record_retry(&self, sqlstate: &str) {
        self.retry_attempts.fetch_add(1, Ordering::Relaxed);
        if sqlstate == "STC2" {
            self.conflicts.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn record_retry_exhausted(&self, _sqlstate: &str) {
        self.retries_exhausted.fetch_add(1, Ordering::Relaxed);
    }

    fn record_error(&self, _operation: &str, _code: &str) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    fn record_transaction_start(&self) {
        self.transactions_total.fetch_add(1, Ordering::Relaxed);
    }
}

impl std::fmt::Debug for TypeqlMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypeqlMetrics")
            .field("snapshot", &self.snapshot())
            .field("errors", &self.errors())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_collector_counts_nothing() {
        let metrics = TypeqlMetrics::new();
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.queries_total, 0);
        assert_eq!(snapshot.transactions_total, 0);
        assert_eq!(metrics.errors(), 0);
        assert_eq!(metrics.query_percentiles().count, 0);
    }

    #[test]
    fn a_query_is_counted_with_its_time_and_a_failed_one_twice() {
        let metrics = TypeqlMetrics::new();
        metrics.record_query("match", "library", Duration::from_micros(40), true);
        metrics.record_query("insert", "library", Duration::from_micros(60), false);
        metrics.record_slow_query("insert", "library", Duration::from_secs(2));
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.queries_total, 2);
        assert_eq!(snapshot.queries_failed, 1);
        assert_eq!(snapshot.slow_queries, 1);
        assert_eq!(snapshot.total_query_time_us, 100);
        assert_eq!(metrics.query_percentiles().count, 2);
    }

    #[test]
    fn a_transaction_is_counted_when_it_starts_and_by_how_it_ends() {
        let metrics = TypeqlMetrics::new();
        for committed in [true, true, false] {
            metrics.record_transaction_start();
            metrics.record_transaction(committed, Duration::from_millis(1));
        }
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.transactions_total, 3);
        assert_eq!(snapshot.transactions_committed, 2);
        assert_eq!(metrics.transactions_rolled_back(), 1);
    }

    #[test]
    fn only_a_rerun_for_a_conflict_is_a_conflict() {
        let metrics = TypeqlMetrics::new();
        metrics.record_retry("STC2");
        metrics.record_retry("TXN2");
        metrics.record_retry_exhausted("STC2");
        metrics.record_error("commit", "TYPEQL_005");
        metrics.record_connection_acquire(Duration::ZERO, true);
        assert_eq!(metrics.retry_attempts(), 2);
        assert_eq!(metrics.snapshot().serialization_conflicts, 1);
        assert_eq!(metrics.retries_exhausted(), 1);
        assert_eq!(metrics.errors(), 1);
        assert!(format!("{metrics:?}").contains("TypeqlMetrics"));
    }
}
