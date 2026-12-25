//! [`register_typeql_metrics`]: every TypeDB pool's metrics, in the process's metrics registry.

use std::sync::Arc;

use fundamental_typeql::{PrometheusMetrics, TypeqlConnections};
use prometheus::Registry;
use tracing::{debug, info, instrument};

use crate::AppError;

/// The prefix of every pool metric the runner registers, as `fundamental_app_info` carries it.
const NAMESPACE: &str = "fundamental";

/// Registers the metrics of every TypeDB pool in `connections` in `registry`, and returns the
/// connections recording through them.
///
/// One set is registered: `fundamental_typeql_*`, what the pools' queries, transactions and
/// reruns record. There are no pool gauges as SQL has: a TypeDB pool is one connection the
/// driver multiplexes. An app that declares no TypeDB pool registers nothing, so its `/metrics`
/// is unchanged.
///
/// # Errors
/// [`AppError::MetricsRefused`] when the registry refuses a metric, as it does a second time.
#[instrument(skip_all)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's and the events' own expansion; the body is two steps"
)]
pub(crate) fn register_typeql_metrics(
    registry: &Registry,
    connections: TypeqlConnections,
) -> Result<TypeqlConnections, AppError> {
    let instances: Vec<String> = connections
        .instances()
        .into_iter()
        .map(|(instance, _)| instance)
        .collect();
    if instances.is_empty() {
        debug!("the app declares no TypeDB pool, so no TypeDB metrics are registered");
        return Ok(connections);
    }
    let recorded = PrometheusMetrics::in_registry(NAMESPACE, registry)
        .map_err(|source| AppError::MetricsRefused { source })?;
    info!(
        instances = ?instances,
        "every TypeDB pool's metrics are registered"
    );
    Ok(connections.with_metrics(Arc::new(recorded)))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use fundamental_core::Error as _;
    use fundamental_typeql::TransactionKind;
    use fundamental_typeql_memory::MemoryTypedb;
    use prometheus::{Encoder, TextEncoder};

    use super::*;

    fn rendered(registry: &Registry) -> String {
        let mut buffer = Vec::new();
        TextEncoder::new()
            .encode(&registry.gather(), &mut buffer)
            .expect("encoded");
        String::from_utf8(buffer).expect("text")
    }

    fn memory_default_pool() -> TypeqlConnections {
        let engine = MemoryTypedb::new().expect("an engine");
        TypeqlConnections::new(Some(engine.pool()), HashMap::new())
    }

    #[test]
    fn an_app_with_no_typedb_pool_registers_nothing() {
        let registry = Registry::new();

        let connections =
            register_typeql_metrics(&registry, TypeqlConnections::new(None, HashMap::new()))
                .expect("nothing to refuse");

        assert!(rendered(&registry).is_empty());
        assert!(connections.metrics().is_none());
    }

    #[tokio::test]
    async fn a_pools_work_is_recorded_in_the_registry() {
        let registry = Registry::new();

        let connections =
            register_typeql_metrics(&registry, memory_default_pool()).expect("registered");
        let pool = connections
            .pool_for_domain("default")
            .expect("the default pool");
        let written = pool.begin(TransactionKind::Write).await.expect("begun");
        written.commit().await.expect("committed");

        assert!(connections.metrics().is_some());
        let text = rendered(&registry);
        assert!(
            text.contains("fundamental_typeql_transactions_committed_total 1"),
            "{text}"
        );
    }

    #[test]
    fn a_second_registration_is_refused_as_serve_008() {
        let registry = Registry::new();
        register_typeql_metrics(&registry, memory_default_pool()).expect("registered");

        let refused = register_typeql_metrics(&registry, memory_default_pool())
            .expect_err("registered twice");

        assert_eq!(refused.error_code(), "SERVE_008");
    }
}
