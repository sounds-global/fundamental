Operations: metrics, slow queries, tracing, timeouts, credential rotation, encryption keys
and health.

Everything here sits above the backend seam, so it is the same whatever engine answers.

# Metrics

A pool records every query, transaction and retry to a
[`DatabaseMetrics`](fundamental_db::DatabaseMetrics) collector.
[`PrometheusMetrics`](crate::PrometheusMetrics) exports them;
[`TypeqlMetrics`](crate::TypeqlMetrics) counts them in memory, for a test.

```rust,no_run
# use fundamental_typeql::{TypeqlConfig, TypeqlPool};
use std::sync::Arc;

use fundamental_typeql::PrometheusMetrics;

# async fn sample(config: &TypeqlConfig) -> Result<(), Box<dyn std::error::Error>> {
let metrics = Arc::new(PrometheusMetrics::new("myapp")?);
let pool = TypeqlPool::connect(config)
    .await?
    .with_metrics(metrics.clone());
// What a `/metrics` route answers.
let scrape: String = metrics.encode()?;
# let _ = (pool, scrape);
# Ok(())
# }
```

[`PrometheusMetrics::in_registry`](crate::PrometheusMetrics::in_registry) registers the
set in a registry the process already scrapes, and
[`TypeqlConnections::with_metrics`](crate::TypeqlConnections::with_metrics) attaches one
collector to every pool of an app. Each metric is the namespace, `typeql_`, and:

| Metric | Labels | Watch for |
|---|---|---|
| `queries_total`, `query_duration_seconds` | `operation`, `database` | load and latency by kind of query |
| `query_errors_total` | `operation`, `database` | refusals by kind of query |
| `errors_total` | `operation`, `code` | which error: `TYPEQL_001`, `TYPEQL_005`, … |
| `slow_queries_total` | `operation`, `database` | queries over the threshold |
| `transactions_total`, `transactions_committed_total`, `transactions_rolled_back_total` | | write and schema transactions; a read one is not counted |
| `transaction_duration_seconds` | `outcome` | long transactions, which conflict more |
| `conflicts_total` | | writers contending for the same data |
| `retry_attempts_total` | `code` | reruns, by the server's code (`STC2`, `TXN2`) |
| `retry_budget_exhausted_total` | `code` | conflicts that reached a caller: alert on this |

Every transaction counted in `transactions_total` ends in one of the other two: one that
is dropped without `commit` or `rollback` (an early return, a cancelled request) is closed
and counted as rolled back.

`operation` is the kind of a query (`match`, `insert`, `define`, …) or `begin`, `commit`,
`rollback`. No label holds a value of a query or the text of a refusal.

# Slow queries

A query slower than the threshold (one second, unless
[`slow_query_threshold`](crate::TypeqlConfig::slow_query_threshold) or
`slow_query_threshold_ms` says otherwise) is logged at `warn` and counted. The event
carries the query's TypeQL text, and never its bound values: values travel beside the
text, so what a user typed is in no log.

# Tracing

Each query, and each begin, commit and rollback, runs in a span
([`create_query_span`](crate::create_query_span),
[`create_transaction_span`](crate::create_transaction_span)), named `db.typeql` and
`db.typeql.transaction`. Each carries `db.system = "typedb"`, `db.operation`, `db.name`
and the OpenTelemetry status of its outcome. Repository and query methods add their own
spans at `debug`.

The server's own account of a refusal can quote the value it refused. It is kept in the
error's `detail` field and nowhere else: not in the message a user reads, and in no log
event above `trace`.

# Timeouts

| Limit | Set with | Default | When it passes |
|---|---|---|---|
| connecting, and opening a transaction | `request_timeout` / `request_timeout_secs` | 30 s | [`Timeout`](crate::TypeqlError::Timeout) |
| how long a transaction may stay open | `transaction_timeout` / `transaction_timeout_secs` | the server's | the server closes it: [`Timeout`](crate::TypeqlError::Timeout) |
| waiting for the schema lock | `schema_lock_timeout` / `schema_lock_timeout_secs` | the server's | [`SchemaLocked`](crate::TypeqlError::SchemaLocked), retryable |

[`BeginOptions`](crate::BeginOptions) sets the last two for one transaction. Opening a
transaction waits for the schema lock while a schema transaction is open: keep migrations
short, and run them when the app deploys, not while it serves.

# Conflicts and retries

[`ConflictRetry`](crate::ConflictRetry) bounds how often a write is run again after a
[`Conflict`](crate::TypeqlError::Conflict) or a held schema lock: three reruns, from 10 ms
doubling to at most one second, a quarter of each wait randomised.
[`TypeqlConfig::with_retry`](crate::TypeqlConfig::with_retry) changes it, and
[`ConflictRetry::never`](crate::ConflictRetry::never) turns it off, for a caller that
retries on its own. A rising `retry_budget_exhausted_total` means transactions that are
too long or too wide, not a budget that is too small.

# Credential rotation

A connection declared with `credentials.source = "vault_dynamic"` runs on a user Vault
minted. [`TypeqlConnections`](crate::TypeqlConnections) follows the lease: when it
rotates, the pool reconnects on the new credential under every handle already taken out
of it, so repositories held since start-up keep working. A transaction open at that moment
finishes on the connection it began on.
[`TypeqlConnections::close`](crate::TypeqlConnections::close) closes the pools and revokes
the leases.

# Encryption keys

An app whose models have [encrypted fields](crate::guide::modelling#encrypted-fields)
attaches its key manager once, to the registry, and every pool taken out of it seals and
opens with it. `with_key_manager` is there with the `encryption` feature.

```rust,no_run
use fundamental_config::FundamentalConfig;
use fundamental_core::Environment;
use fundamental_encryption::KeyManager;
use fundamental_secrets::VaultClient;
use fundamental_typeql::TypeqlConnections;

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let config = FundamentalConfig::new(Environment::Development);
let vault = VaultClient::from_settings(&config.secrets).await?;
let keys = KeyManager::from_settings(&config.encryption, vault.as_ref()).await?;
let connections =
    TypeqlConnections::from_settings(&config.database, config.environment, vault.as_ref())
        .await?
        .with_key_manager(keys);
# let _ = connections;
# Ok(())
# }
```

A key is rotated in the key manager, by adding a version; nothing in TypeDB changes when it
is. An envelope names the key and the version that sealed it:

- a process that holds the old and the new version opens both, and seals under the new;
- a stored value moves to the new version when its instance is next written, and not
  before: to retire an old version, `update` every instance that still names it, then drop
  it from the key manager;
- a process that does not hold the version an envelope names cannot read that instance
  ([`Sealed`](crate::TypeqlError::Sealed), `TYPEQL_032`), so roll a new version out to
  every process before any of them seals with it.

Neither a secret nor an envelope is in a log, a span or a metric label: an encrypted value
is bound to its query like any other value, and a refusal names the type and the attribute
only.

# Health

[`TypeqlPool::ping`](crate::TypeqlPool::ping) asks the server whether the database is
there. [`health_check`](crate::TypeqlPool::health_check) is the same as the engine-neutral
[`HealthCheck`](fundamental_db::HealthCheck), and
[`TypeqlConnections::health`](crate::TypeqlConnections::health) answers it for every
declared connection, by name, for a readiness route. A pool holds one connection, so
[`status`](crate::TypeqlPool::status) has no pool to describe beyond it.

# Administration

[`DriverBackend`](crate::DriverBackend) creates and drops databases and users, for
provisioning and for tests. An app's own pool cannot: it is given one database that exists.
