//! [`TransactionEnd`]: the one record of how a transaction ended, however it ended.

use std::time::Instant;

use tracing::debug;

use crate::TransactionKind;
use crate::telemetry::Telemetry;

/// Records the end of one transaction exactly once.
///
/// A transaction that is committed or rolled back says so with [`ended`](Self::ended). One
/// that is dropped instead (its owner returned early, or its future was cancelled) is closed
/// by its backend, which discards what it wrote: this records it as rolled back, so every
/// transaction counted as started is also counted as ended.
pub(crate) struct TransactionEnd {
    telemetry: Telemetry,
    kind: TransactionKind,
    began: Instant,
    recorded: bool,
}

impl TransactionEnd {
    /// The end of a transaction of `kind` that opens now, and is counted as started.
    pub(crate) fn of(kind: TransactionKind, telemetry: Telemetry) -> Self {
        telemetry.began(kind);
        Self {
            telemetry,
            kind,
            began: Instant::now(),
            recorded: false,
        }
    }

    /// The transaction ended by a commit or a rollback, and `committed` says which held.
    pub(crate) fn ended(mut self, committed: bool) {
        self.record(committed);
    }

    fn record(&mut self, committed: bool) {
        self.recorded = true;
        self.telemetry
            .ended(self.kind, committed, self.began.elapsed());
    }
}

impl Drop for TransactionEnd {
    fn drop(&mut self) {
        if self.recorded {
            return;
        }
        if self.kind != TransactionKind::Read {
            debug!(
                kind = %self.kind,
                "transaction dropped before commit or rollback: closed, and counted as rolled back"
            );
        }
        self.record(false);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::PrometheusMetrics;

    fn counted() -> (Telemetry, Arc<PrometheusMetrics>) {
        let metrics = Arc::new(PrometheusMetrics::new("probe").expect("the collector registers"));
        let mut telemetry = Telemetry::new();
        telemetry.set_metrics(metrics.clone());
        (telemetry, metrics)
    }

    fn exported(metrics: &PrometheusMetrics, series: &str) -> bool {
        let output = metrics.encode().expect("the registry encodes");
        output.lines().any(|line| line == series)
    }

    #[test]
    fn an_end_that_is_dropped_is_counted_as_rolled_back() {
        let (telemetry, metrics) = counted();

        drop(TransactionEnd::of(TransactionKind::Write, telemetry));

        assert!(exported(&metrics, "probe_typeql_transactions_total 1"));
        assert!(exported(
            &metrics,
            "probe_typeql_transactions_rolled_back_total 1"
        ));
    }

    #[test]
    fn an_end_that_was_said_is_counted_once_and_not_again_when_dropped() {
        let (telemetry, metrics) = counted();

        TransactionEnd::of(TransactionKind::Schema, telemetry).ended(true);

        assert!(exported(
            &metrics,
            "probe_typeql_transactions_committed_total 1"
        ));
        assert!(exported(
            &metrics,
            "probe_typeql_transactions_rolled_back_total 0"
        ));
    }

    #[test]
    fn a_read_that_is_dropped_is_no_transaction_to_count() {
        let (telemetry, metrics) = counted();

        drop(TransactionEnd::of(TransactionKind::Read, telemetry));

        assert!(exported(&metrics, "probe_typeql_transactions_total 0"));
        assert!(exported(
            &metrics,
            "probe_typeql_transactions_rolled_back_total 0"
        ));
    }
}
