//! [`register_pool_metrics`]: every SQL pool's metrics, in the process's metrics registry.

use std::sync::Arc;

use fundamental_sql::{PrometheusMetrics, SqlConnections, SqlPoolGauges};
use prometheus::Registry;
use tracing::{debug, info, instrument};

use crate::AppError;

/// The prefix of every pool metric the runner registers, as `fundamental_app_info` carries it.
const NAMESPACE: &str = "fundamental";

/// Registers the metrics of every pool in `connections` in `registry`, and returns the
/// connections recording through them.
///
/// Two sets are registered: `fundamental_sql_pool_*`, each pool's connections, ceiling and
/// waiters read at the scrape and labelled by `instance`; and `fundamental_sql_*`, what the
/// pools' queries, transactions and connection acquires record. An app that declares no pool
/// registers neither, so its `/metrics` is unchanged.
///
/// # Errors
/// [`AppError::MetricsRefused`] when the registry refuses a metric, as it does a second time.
#[instrument(skip_all)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's and the events' own expansion; the body is three steps"
)]
pub(crate) fn register_pool_metrics(
    registry: &Registry,
    connections: SqlConnections,
) -> Result<SqlConnections, AppError> {
    let instances: Vec<String> = connections
        .instances()
        .into_iter()
        .map(|(instance, _)| instance)
        .collect();
    if instances.is_empty() {
        debug!("the app declares no sql pool, so no pool metrics are registered");
        return Ok(connections);
    }
    let refused = |source| AppError::MetricsRefused { source };
    let recorded = PrometheusMetrics::in_registry(NAMESPACE, registry).map_err(refused)?;
    let connections = connections.with_metrics(Arc::new(recorded));
    let gauges = SqlPoolGauges::new(NAMESPACE, connections.clone()).map_err(refused)?;
    registry.register(Box::new(gauges)).map_err(refused)?;
    info!(
        instances = ?instances,
        "every sql pool's metrics are registered"
    );
    Ok(connections)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use fundamental_sql::{SqlConfig, SqlPool};
    use prometheus::{Encoder, TextEncoder};

    use super::*;

    fn rendered(registry: &Registry) -> String {
        let mut buffer = Vec::new();
        TextEncoder::new()
            .encode(&registry.gather(), &mut buffer)
            .expect("the registry encodes");
        String::from_utf8(buffer).expect("text")
    }

    #[test]
    fn an_app_with_no_pool_registers_nothing() {
        let registry = Registry::new();

        let connections =
            register_pool_metrics(&registry, SqlConnections::new(None, HashMap::new()))
                .expect("nothing to refuse");

        assert!(registry.gather().is_empty(), "{}", rendered(&registry));
        assert!(connections.metrics().is_none());
    }

    fn lazy_default_pool() -> SqlConnections {
        let pool =
            SqlPool::connect_lazy(&SqlConfig::development("postgresql://www@127.0.0.1:1/www"))
                .expect("a lazy pool");
        SqlConnections::new(Some(pool), HashMap::new())
    }

    #[tokio::test]
    async fn each_pool_is_rendered_by_its_instance_and_its_queries_are_recorded() {
        let registry = Registry::new();

        let connections =
            register_pool_metrics(&registry, lazy_default_pool()).expect("registered");

        let text = rendered(&registry);
        assert!(
            text.contains("fundamental_sql_pool_connections_max{instance=\"default\"} 10"),
            "{text}"
        );
        assert!(
            text.contains("fundamental_sql_transactions_total"),
            "{text}"
        );
        assert!(
            connections.metrics().is_some(),
            "the pools record through the set"
        );
    }

    #[tokio::test]
    async fn metrics_registered_a_second_time_are_refused() {
        let registry = Registry::new();
        PrometheusMetrics::in_registry(NAMESPACE, &registry).expect("the first set");

        let refused = register_pool_metrics(&registry, lazy_default_pool())
            .expect_err("the set is already there");

        assert!(matches!(refused, AppError::MetricsRefused { .. }));
    }
}
