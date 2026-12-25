//! [`PrometheusMetrics`]: TypeDB operations exported to Prometheus.

use std::time::Duration;

use fundamental_db::{DEFAULT_DURATION_BUCKETS, DatabaseMetrics};
use prometheus::core::Collector;
use prometheus::{
    Counter, CounterVec, Encoder, HistogramOpts, HistogramVec, Opts, Registry, TextEncoder,
};

/// The buckets of the transaction-duration histogram, in seconds.
const TRANSACTION_BUCKETS: &[f64] = &[0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];

/// The server's code of an isolation conflict.
const CONFLICT: &str = "STC2";

/// Prometheus metrics collector for TypeDB.
///
/// Every metric is prefixed with the `namespace` it was made with, then `typeql_`:
///
/// | metric | labels |
/// |---|---|
/// | `typeql_queries_total` | `operation`, `database` |
/// | `typeql_query_duration_seconds` | `operation`, `database` |
/// | `typeql_query_errors_total` | `operation`, `database` |
/// | `typeql_slow_queries_total` | `operation`, `database` |
/// | `typeql_errors_total` | `operation`, `code` |
/// | `typeql_transactions_total` | |
/// | `typeql_transactions_committed_total` | |
/// | `typeql_transactions_rolled_back_total` | |
/// | `typeql_transaction_duration_seconds` | `outcome` |
/// | `typeql_conflicts_total` | |
/// | `typeql_retry_attempts_total` | `code` |
/// | `typeql_retry_budget_exhausted_total` | `code` |
///
/// `operation` is the kind of a query (`match`, `insert`, `define`, …) or `begin`, `commit`,
/// `rollback`; `database` the database's name; `code` on `typeql_errors_total` the error's own
/// code (`TYPEQL_005`), and on the retry counters the server's (`STC2`). No label holds a value
/// of a query or the text of a refusal. Transactions are the write and schema ones: a read
/// transaction commits nothing and is not counted.
///
/// ```
/// use std::sync::Arc;
/// use std::time::Duration;
///
/// use fundamental_db::DatabaseMetrics;
/// use fundamental_typeql::PrometheusMetrics;
///
/// # fn main() -> Result<(), prometheus::Error> {
/// let metrics = Arc::new(PrometheusMetrics::new("myapp")?);
/// // Attached with `TypeqlPool::with_metrics(metrics.clone())`, the pool records these:
/// metrics.record_query("insert", "library", Duration::from_millis(3), true);
/// metrics.record_transaction(true, Duration::from_millis(5));
///
/// assert!(metrics.encode()?.contains("myapp_typeql_queries_total"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct PrometheusMetrics {
    registry: Registry,
    queries: QuerySeries,
    transactions: TransactionSeries,
    retries: RetrySeries,
}

impl PrometheusMetrics {
    /// Creates a collector in a registry of its own, with `namespace` as every metric's prefix.
    ///
    /// # Errors
    /// Returns an error if a metric cannot be made, as with a `namespace` no metric can be
    /// named by.
    pub fn new(namespace: &str) -> Result<Self, prometheus::Error> {
        Self::with_buckets(namespace, DEFAULT_DURATION_BUCKETS.to_vec())
    }

    /// [`new`](Self::new) with custom query-duration buckets, in seconds.
    ///
    /// # Errors
    /// As [`new`](Self::new).
    pub fn with_buckets(namespace: &str, buckets: Vec<f64>) -> Result<Self, prometheus::Error> {
        Self::in_registry_with_buckets(namespace, &Registry::new(), buckets)
    }

    /// Registers this metric set into a registry the caller already owns, so a process-wide
    /// scrape reads it.
    ///
    /// ```
    /// use fundamental_typeql::PrometheusMetrics;
    /// use prometheus::Registry;
    ///
    /// # fn main() -> Result<(), prometheus::Error> {
    /// let registry = Registry::new();
    /// let metrics = PrometheusMetrics::in_registry("acme", &registry)?;
    /// # let _ = metrics;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Returns an error if registration fails, most often because a set with the same
    /// `namespace` is already in this registry.
    pub fn in_registry(namespace: &str, registry: &Registry) -> Result<Self, prometheus::Error> {
        Self::in_registry_with_buckets(namespace, registry, DEFAULT_DURATION_BUCKETS.to_vec())
    }

    /// [`in_registry`](Self::in_registry) with custom query-duration buckets, in seconds.
    ///
    /// # Errors
    /// As [`in_registry`](Self::in_registry).
    pub fn in_registry_with_buckets(
        namespace: &str,
        registry: &Registry,
        buckets: Vec<f64>,
    ) -> Result<Self, prometheus::Error> {
        let (metrics, collectors) = Self::collectors_with_buckets(namespace, registry, buckets)?;
        for collector in collectors {
            registry.register(collector)?;
        }
        Ok(metrics)
    }

    /// Builds the whole metric set without registering it, so a caller can read each
    /// collector's labels first; the caller owes the registration.
    ///
    /// # Errors
    /// As [`in_registry`](Self::in_registry), minus the registration failures.
    pub fn collectors(
        namespace: &str,
        registry: &Registry,
    ) -> Result<(Self, Vec<Box<dyn Collector>>), prometheus::Error> {
        Self::collectors_with_buckets(namespace, registry, DEFAULT_DURATION_BUCKETS.to_vec())
    }

    /// [`collectors`](Self::collectors) with custom query-duration buckets, in seconds.
    ///
    /// # Errors
    /// As [`collectors`](Self::collectors).
    pub fn collectors_with_buckets(
        namespace: &str,
        registry: &Registry,
        buckets: Vec<f64>,
    ) -> Result<(Self, Vec<Box<dyn Collector>>), prometheus::Error> {
        let queries = QuerySeries::new(namespace, buckets)?;
        let transactions = TransactionSeries::new(namespace)?;
        let retries = RetrySeries::new(namespace)?;
        let mut collectors = queries.collectors();
        collectors.extend(transactions.collectors());
        collectors.extend(retries.collectors());
        let metrics = Self {
            registry: registry.clone(),
            queries,
            transactions,
            retries,
        };
        Ok((metrics, collectors))
    }

    /// Encodes all metrics of the registry in Prometheus text format.
    ///
    /// # Errors
    /// Returns a [`prometheus::Error`] if the registry fails to encode, or the encoder
    /// produces non-UTF-8 bytes.
    pub fn encode(&self) -> Result<String, prometheus::Error> {
        let mut buffer = Vec::new();
        TextEncoder::new().encode(&self.registry.gather(), &mut buffer)?;
        String::from_utf8(buffer).map_err(|error| {
            prometheus::Error::Msg(format!(
                "prometheus text encoder produced non-UTF-8 output: {error}"
            ))
        })
    }

    /// The registry the metrics are in, for registering custom metrics beside them.
    #[must_use]
    pub const fn registry(&self) -> &Registry {
        &self.registry
    }
}

impl DatabaseMetrics for PrometheusMetrics {
    /// `table` is the database's name: a TypeQL query names no one type to label it by.
    fn record_query(&self, operation: &str, table: &str, duration: Duration, success: bool) {
        let labels = &[operation, table];
        self.queries.total.with_label_values(labels).inc();
        self.queries
            .duration
            .with_label_values(labels)
            .observe(duration.as_secs_f64());
        if !success {
            self.queries.failed.with_label_values(labels).inc();
        }
    }

    fn record_connection_acquire(&self, _duration: Duration, _success: bool) {
        // The driver multiplexes one connection: nothing is acquired.
    }

    fn record_slow_query(&self, operation: &str, table: &str, _duration: Duration) {
        self.queries
            .slow
            .with_label_values(&[operation, table])
            .inc();
    }

    fn record_transaction(&self, committed: bool, duration: Duration) {
        let (ended, outcome) = if committed {
            (&self.transactions.committed, "committed")
        } else {
            (&self.transactions.rolled_back, "rolled_back")
        };
        ended.inc();
        self.transactions
            .duration
            .with_label_values(&[outcome])
            .observe(duration.as_secs_f64());
    }

    fn record_retry(&self, sqlstate: &str) {
        self.retries.attempts.with_label_values(&[sqlstate]).inc();
        if sqlstate == CONFLICT {
            self.retries.conflicts.inc();
        }
    }

    fn record_retry_exhausted(&self, sqlstate: &str) {
        self.retries.exhausted.with_label_values(&[sqlstate]).inc();
    }

    fn record_error(&self, operation: &str, code: &str) {
        self.queries
            .errors
            .with_label_values(&[operation, code])
            .inc();
    }

    fn record_transaction_start(&self) {
        self.transactions.started.inc();
    }
}

/// The series of queries, and of the errors of every operation.
#[derive(Debug, Clone)]
struct QuerySeries {
    total: CounterVec,
    duration: HistogramVec,
    failed: CounterVec,
    slow: CounterVec,
    errors: CounterVec,
}

impl QuerySeries {
    fn new(namespace: &str, buckets: Vec<f64>) -> Result<Self, prometheus::Error> {
        let by_query = &["operation", "database"];
        let duration = HistogramOpts::new(
            "typeql_query_duration_seconds",
            "TypeQL query duration in seconds",
        )
        .namespace(namespace)
        .buckets(buckets);
        Ok(Self {
            total: counter_vec(
                namespace,
                "typeql_queries_total",
                "Total number of TypeQL queries",
                by_query,
            )?,
            duration: HistogramVec::new(duration, by_query)?,
            failed: counter_vec(
                namespace,
                "typeql_query_errors_total",
                "Total number of failed TypeQL queries",
                by_query,
            )?,
            slow: counter_vec(
                namespace,
                "typeql_slow_queries_total",
                "TypeQL queries exceeding the slow threshold",
                by_query,
            )?,
            errors: counter_vec(
                namespace,
                "typeql_errors_total",
                "Failed TypeDB operations, by the code of the error that failed them",
                &["operation", "code"],
            )?,
        })
    }

    fn collectors(&self) -> Vec<Box<dyn Collector>> {
        vec![
            Box::new(self.total.clone()),
            Box::new(self.duration.clone()),
            Box::new(self.failed.clone()),
            Box::new(self.slow.clone()),
            Box::new(self.errors.clone()),
        ]
    }
}

/// The series of write and schema transactions.
#[derive(Debug, Clone)]
struct TransactionSeries {
    started: Counter,
    committed: Counter,
    rolled_back: Counter,
    duration: HistogramVec,
}

impl TransactionSeries {
    fn new(namespace: &str) -> Result<Self, prometheus::Error> {
        let duration = HistogramOpts::new(
            "typeql_transaction_duration_seconds",
            "TypeDB transaction duration in seconds",
        )
        .namespace(namespace)
        .buckets(TRANSACTION_BUCKETS.to_vec());
        Ok(Self {
            started: counter(
                namespace,
                "typeql_transactions_total",
                "Total TypeDB write and schema transactions started",
            )?,
            committed: counter(
                namespace,
                "typeql_transactions_committed_total",
                "Successfully committed TypeDB transactions",
            )?,
            rolled_back: counter(
                namespace,
                "typeql_transactions_rolled_back_total",
                "Rolled back TypeDB transactions",
            )?,
            duration: HistogramVec::new(duration, &["outcome"])?,
        })
    }

    fn collectors(&self) -> Vec<Box<dyn Collector>> {
        vec![
            Box::new(self.started.clone()),
            Box::new(self.committed.clone()),
            Box::new(self.rolled_back.clone()),
            Box::new(self.duration.clone()),
        ]
    }
}

/// The series of transactions run again.
#[derive(Debug, Clone)]
struct RetrySeries {
    conflicts: Counter,
    attempts: CounterVec,
    exhausted: CounterVec,
}

impl RetrySeries {
    fn new(namespace: &str) -> Result<Self, prometheus::Error> {
        Ok(Self {
            conflicts: counter(
                namespace,
                "typeql_conflicts_total",
                "TypeDB isolation conflicts a transaction was run again for (STC2)",
            )?,
            attempts: counter_vec(
                namespace,
                "typeql_retry_attempts_total",
                "Transaction retry attempts, by the server code that caused them",
                &["code"],
            )?,
            exhausted: counter_vec(
                namespace,
                "typeql_retry_budget_exhausted_total",
                "Retry budgets spent without success, by the server code that spent them",
                &["code"],
            )?,
        })
    }

    fn collectors(&self) -> Vec<Box<dyn Collector>> {
        vec![
            Box::new(self.conflicts.clone()),
            Box::new(self.attempts.clone()),
            Box::new(self.exhausted.clone()),
        ]
    }
}

fn counter(namespace: &str, name: &str, help: &str) -> Result<Counter, prometheus::Error> {
    Counter::with_opts(Opts::new(name, help).namespace(namespace))
}

fn counter_vec(
    namespace: &str,
    name: &str,
    help: &str,
    labels: &[&str],
) -> Result<CounterVec, prometheus::Error> {
    CounterVec::new(Opts::new(name, help).namespace(namespace), labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exported(record: impl FnOnce(&PrometheusMetrics)) -> String {
        let metrics = PrometheusMetrics::new("probe").expect("the collector registers");
        record(&metrics);
        metrics.encode().expect("the registry encodes")
    }

    #[test]
    fn a_query_is_counted_and_timed_by_its_kind_and_its_database() {
        let output = exported(|metrics| {
            metrics.record_query("insert", "library", Duration::from_millis(10), true);
            metrics.record_query("insert", "library", Duration::from_millis(10), false);
        });
        let labels = r#"{database="library",operation="insert"}"#;
        assert!(
            output.contains(&format!("probe_typeql_queries_total{labels} 2")),
            "{output}"
        );
        assert!(
            output.contains(&format!("probe_typeql_query_errors_total{labels} 1")),
            "{output}"
        );
        assert!(
            output.contains("probe_typeql_query_duration_seconds_count"),
            "{output}"
        );
    }

    #[test]
    fn a_slow_query_and_an_error_are_counted_under_their_own_names() {
        let output = exported(|metrics| {
            metrics.record_slow_query("match", "library", Duration::from_secs(2));
            metrics.record_error("commit", "TYPEQL_005");
        });
        assert!(
            output.contains(
                r#"probe_typeql_slow_queries_total{database="library",operation="match"} 1"#
            ),
            "{output}"
        );
        assert!(
            output.contains(r#"probe_typeql_errors_total{code="TYPEQL_005",operation="commit"} 1"#),
            "{output}"
        );
    }

    #[test]
    fn a_transaction_is_counted_when_it_starts_and_by_how_it_ends() {
        let output = exported(|metrics| {
            for committed in [true, false, false] {
                metrics.record_transaction_start();
                metrics.record_transaction(committed, Duration::from_millis(50));
            }
        });
        assert!(
            output.contains("probe_typeql_transactions_total 3"),
            "{output}"
        );
        assert!(
            output.contains("probe_typeql_transactions_committed_total 1"),
            "{output}"
        );
        assert!(
            output.contains("probe_typeql_transactions_rolled_back_total 2"),
            "{output}"
        );
        assert!(
            output.contains(
                r#"probe_typeql_transaction_duration_seconds_count{outcome="rolled_back"} 2"#
            ),
            "{output}"
        );
    }

    #[test]
    fn a_rerun_is_counted_by_its_code_and_only_a_conflict_as_one() {
        let output = exported(|metrics| {
            metrics.record_retry("STC2");
            metrics.record_retry("TXN2");
            metrics.record_retry_exhausted("STC2");
            metrics.record_connection_acquire(Duration::ZERO, true);
        });
        assert!(
            output.contains("probe_typeql_conflicts_total 1"),
            "{output}"
        );
        assert!(
            output.contains(r#"probe_typeql_retry_attempts_total{code="TXN2"} 1"#),
            "{output}"
        );
        assert!(
            output.contains(r#"probe_typeql_retry_budget_exhausted_total{code="STC2"} 1"#),
            "{output}"
        );
    }

    #[test]
    fn the_same_namespace_registers_once_in_a_registry() {
        let registry = Registry::new();
        let first = PrometheusMetrics::in_registry("acme", &registry).expect("the first set");
        assert!(std::ptr::eq(first.registry(), first.registry()));
        PrometheusMetrics::in_registry("acme", &registry).expect_err("a second set of that name");
        PrometheusMetrics::in_registry("other", &registry).expect("another namespace");
    }

    #[test]
    fn the_collectors_can_be_read_before_they_are_registered() {
        let registry = Registry::new();
        let (_, collectors) = PrometheusMetrics::collectors("acme", &registry).expect("collectors");
        let names: Vec<String> = collectors
            .iter()
            .flat_map(|collector| collector.desc())
            .map(|desc| desc.fq_name.clone())
            .collect();
        assert_eq!(names.len(), 12, "{names:?}");
        assert!(names.contains(&"acme_typeql_queries_total".to_owned()));
        assert!(registry.gather().is_empty());
    }

    #[test]
    fn custom_buckets_reach_the_query_histogram() {
        let metrics = PrometheusMetrics::with_buckets("probe", vec![0.5, 42.0]).expect("made");
        metrics.record_query("match", "library", Duration::from_millis(1), true);
        let output = metrics.encode().expect("encodes");
        assert!(output.contains(r#"le="42""#), "{output}");
    }
}
