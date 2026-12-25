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
collector to every pool of an app. A served app has done both: the pools it opens record
in the process's registry under the namespace `fundamental`, and the admin port's `/metrics`
renders them. Each metric is the namespace, `typeql_`, and:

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

A pool keeps its own lease renewed: it is rotated for as long as it, a clone of it or a
repository taken out of it is held, also after the registry it came from is dropped. So the
pool a migrate binary opens with `fundamental::app::typeql_pool` outlasts its first lease,
however long the run. When the last holder is dropped the renewal stops and the lease runs
out at its TTL; [`TypeqlPool::close`](crate::TypeqlPool::close) revokes it at once.

A served app leases from the vault session its surfaces share, and its start fails with
`SERVE_011` when the vault gives no credential
([`CredentialUnleased`](crate::TypeqlError::CredentialUnleased), `TYPEQL_033`, in its
chain). Each rotation is two `info` events, `rotated vault db credential` and `connection
reconnected and swapped after credential rotation`; a rotation that fails leaves the pool
on the credential it has and is tried again on a backoff from five seconds to a minute,
logged at `error`. No secrets engine ships a TypeDB plugin: the mount is one whose
`creds/<role>` answers a username, a password and a lease, as Vault's database engine does.

# Encryption keys

An app whose models have [encrypted fields](crate::guide::modelling#encrypted-fields)
attaches its key manager once, to the registry, and every pool taken out of it seals and
opens with it. `with_key_manager` is there with the `encryption` feature. A served app
attaches it in its state, to the registry it is served with:
`served.typeql_connections().clone().with_key_manager(keys)`.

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
- a stored value moves to the new version when its instance is next written, or when it
  is resealed, and not before;
- a process that does not hold the version an envelope names cannot read that instance
  ([`Sealed`](crate::TypeqlError::Sealed), `TYPEQL_032`), so roll a new version out to
  every process before any of them seals with it.

## Retiring a key: `stale` and `reseal`

A value is **stale** when its envelope names another key than its field names today, or
another version than the newest the key manager holds. Two commands count the stale values
and move them, for every model of the app at once:

```text
$ fun keys stale
typeql patient (Patient): 2 stale instance(s)
typeql inpatient (Inpatient): 1 stale instance(s)
total: 3 stale in 2 of 2 model(s)
migrate stale [MIGRATE_KEYS_005]: 2 model(s) hold values that are not under their field's current key, …

$ fun keys reseal --batch-size 200
typeql patient (Patient): 2 rewritten, 0 skipped, 0 failed
typeql inpatient (Inpatient): 2 rewritten, 0 skipped, 0 failed
total: 4 rewritten, 0 skipped, 0 failed in 2 model(s), 0 not clean
```

They run the app's migrate binary (`migrate stale`, `migrate reseal`), chosen as
`fun migrate apply` chooses it (`--app`, `--bin`), because that is where the models, the
connection and the app's configuration already meet. Nothing is listed twice:

- **The models** are the entities and relations of the schema the binary registers,
  `typeql = (<connection>, <schema fn>)`, that hold an encrypted field of their own or an
  inherited one ([`TypeqlSchema::sealed_models`](crate::migration::TypeqlSchema::sealed_models)).
  The SQL and CQL models the same binary lists are covered by the same run, under `sql`
  and `cql`. A type registered by hand (`entity_type`) has no Rust model and is not
  covered.
- **The keys** are the app's: the key manager its `[encryption]` settings describe, built
  as above, or the one `migrate_main!` is given as `keys = <expr>`. An app whose keys are
  configuration values declares their purposes in code, and gives its own. With no key
  manager the commands refuse (`MIGRATE_KEYS_002`) and read nothing.
- **A subtype is a model of its own.** Each model is read as its repository reads it, the
  instances of exactly its type, so an inpatient's values, the diagnosis it inherits among
  them, are counted and rewritten once, under `inpatient`, and never under `patient`.

| Flag | Meaning |
|---|---|
| `--model <name>` | Only this model, by its label or its Rust type; repeatable. A name that is no model with an encrypted field is refused (`MIGRATE_KEYS_003`). |
| `--engine <sql \| cql \| typeql>` | Only this engine's models; the others are not connected to. |
| `--batch-size <n>` | `reseal`: the values one batch rewrites (500). |
| `--max-batches <n>` | `reseal`: stop each model after this many batches; the run is then not clean, and a later one goes on. |
| `--dry-run` | `reseal`: write nothing, and count as `stale` does. |

The exit status is what a pipeline gates on:

| `fun keys stale` | `fun keys reseal` | Exit |
|---|---|---|
| No model holds a stale value: every older version can be retired. | Every model's run was clean. | 0 |
| A model holds a stale value (`CLI_130`; the binary exits 3, `MIGRATE_KEYS_005`). | A value was left stale: its key is not held, it does not open, or `--max-batches` stopped the run (`CLI_131`; the binary exits 3, `MIGRATE_KEYS_006`). The model's line says which: `; not held: pii v1 (2)`. | not 0 |
| The command could not run (`CLI_132`; the binary exits 1 with its own code). | The same. | not 0 |

### From code

The commands call what a repository offers, with the `encryption` feature, and a program
of the app's own may call it too, for one model:

```rust,no_run
use fundamental_core::secrets::SecretString;
use fundamental_db::ResealOptions;
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlError, TypeqlPool};

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii")]
    diagnosis: SecretString,
}

# async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
let patients = pool.repository::<Patient>();
let report = patients.reseal(&ResealOptions::new().with_batch_size(200)).await?;
// Nothing names the old version any more: it can leave the key manager.
if report.is_clean() && patients.stale().await? == 0 {
    println!("{} values moved", report.rewritten());
}
# Ok(())
# }
```

- `stale()` asks TypeDB for the instances holding a value without the current key and
  version in its envelope. Only the envelope's header is looked at, in the database:
  nothing is decrypted and no value leaves it. The soft-deleted are counted.
- `reseal(&options)` opens each stale value with the held key its envelope names, seals it
  under the field's key at its current version, for the same instance and attribute, and
  stores it in place of the old one. It works a field at a time, in batches of
  `batch_size` values (500 unless set), each batch in a write transaction of its own.
  `with_max_batches` stops a run early; its report then says it is not `complete()`.
- **It can be run again, and beside traffic.** A run that stops, or fails, leaves every
  finished batch stored, and the next run finds only what is still stale. A value is
  replaced only if it is still the envelope that was read: one an application write changed
  meanwhile is left to that write and counted as `skipped()`, and a batch that conflicts
  with a concurrent commit is run again on what is stored by then. A write is never undone.
- **A key that is not held is reported, not fatal.** A value whose envelope names a key or
  a version this process does not hold is counted in `failed()` and listed by key and
  version in `not_held()`; one that does not open though its key is held (it was moved, or
  changed by hand) is counted in `refused()`. Neither is written, and both stay stale.
- It is asked of the pool's repository: on a transaction's it is refused
  ([`ResealInTransaction`](crate::TypeqlError::ResealInTransaction), `TYPEQL_045`). It
  needs the pool's key manager (`TYPEQL_031`), which must hold every key the model's fields
  name today (`TYPEQL_032`); nothing is written otherwise.
- A repository reads exactly its own type: reseal a subtype through the subtype's
  repository, which reaches the encrypted fields it inherits too, and a keyed relation
  through its relation repository.

To retire a version, or a key a field no longer names: give every process the new one,
run `fun keys reseal`, see `fun keys stale` exit 0, then take the old one out of the key
manager. From code, that is every report `is_clean()` and `stale()` at 0 for every model
that names the key.

## Converting a field in place

A field that is [in transition](crate::guide::modelling#a-field-in-transition-sealing-and-unsealing)
holds plain text and envelopes side by side. The repository of its model counts what is
left to convert and converts it, with the `encryption` feature:

| Field | Count | Run |
|---|---|---|
| `sealing` (becoming encrypted) | `stored_plain()` | `seal_stored(&options)` |
| `unsealing` (becoming plain) | `stored_sealed()` | `open_stored(&options)` |

They work as `stale` and `reseal` do, and answer the same report:

- The count is made in the database, on the start of each value only; it needs no key, and
  the soft-deleted are counted.
- A run works a field at a time, in batches of `batch_size` values, each in a write
  transaction of its own, and can be stopped (`with_max_batches`), run again and run
  beside traffic: a value is replaced only if it is still what was read, so one a write
  changed meanwhile is left to that write and counted as `skipped()`. A second run finds
  nothing and writes nothing.
- `seal_stored` needs the key manager (`TYPEQL_031`) and the key each field names
  (`TYPEQL_032`). `open_stored` needs the key manager, and opens each envelope under the
  key it names: one whose key or version is not held is counted in `failed()` and listed in
  `not_held()`, one that does not open in `refused()`, and both stay as they are.
- On a transaction's repository both runs are refused
  ([`ConvertInTransaction`](crate::TypeqlError::ConvertInTransaction), `TYPEQL_050`).
- A repository converts exactly its own type: a subtype through the subtype's repository,
  a keyed relation through its relation repository.
- `stale` and `reseal` leave a field in transition alone: finish the transition, then
  reseal.

The conversion is done when the count is 0 for every model that owns the field and every
report `is_clean()`. The migration that ends the transition checks it again, against what
is stored at that moment (`TYPEQL_MIG_020`, `TYPEQL_MIG_021`): see
[`migrations`](crate::guide::migrations#making-a-stored-field-encrypted).

Neither a secret nor an envelope is in a log, a span or a metric label: an encrypted value
is bound to its query like any other value, and a refusal names the type and the attribute
only.

# Health

[`TypeqlPool::ping`](crate::TypeqlPool::ping) asks the server whether the database is
there. [`health_check`](crate::TypeqlPool::health_check) is the same as the engine-neutral
[`HealthCheck`](fundamental_db::HealthCheck), and
[`TypeqlConnections::health`](crate::TypeqlConnections::health) answers it for every
declared connection, by name, for a readiness route. A served app probes its default pool
as the readiness probe `typeql` on its admin port; a probe for another domain is one line,
`App::probe(|served| Ok(PoolProbe::new("graph", served.typeql_pool("graph")?)))`. A pool
holds one connection, so
[`status`](crate::TypeqlPool::status) has no pool to describe beyond it.

# Administration

[`DriverBackend`](crate::DriverBackend) creates and drops databases and users, for
provisioning and for tests. An app's own pool cannot: it is given one database that exists.

# Known TypeDB defects

Two queries make TypeDB panic, and a TypeDB server exits on a panic: the process ends with
code 1, every connection to it is cut, and it answers again only once it is started again.
The data is kept. The first is never sent: [a comparison of two
literals](crate::guide::hand_written#a-comparison-of-two-literals-is-never-sent). The
second cannot be told from a query's text, so nothing refuses it.

## A `try` block or an `or` branch that joins

[typedb issue 8128](https://github.com/typedb/typedb/issues/8128), seen on TypeDB 3.15.0
and 3.16.0-rc2. A read panics with `range end index … out of range for slice of length …`
at `executor/read/immediate_executor.rs` when a `try` block, or a branch of an `or`, joins:
it goes on from a variable to a new one and then reads from that one, and something repeats
on the way, such as a player with several attributes or a relation with several players of
a role.

```text
match try { $t links (employee: $s); $s has $y; };
match $t isa employment;
  { $t links (employee: $s); $s has $y; } or { $t links (employer: $s); $s has $y; };
```

Whether it panics depends on the plan TypeDB picks, and so on how much is stored: a query
that ran for months starts to panic. On a database of three employed people the first
query above ended the server ten times out of ten, a second after the data was written,
and never before TypeDB had counted what is stored. Naming the attribute type
(`$s has name $y`) and putting the branches in a `match` stage of their own do not help:
both still panicked.

What held, each over some four hundred fresh plans on the in-process engine, is a join
that is outside the block, with one statement left in each branch:

```text
# the join first, the optional read alone in its block
match $t links (employee: $s); try { $s has $y; };
# one statement a branch
match $t links (employee: $s); { $s has name $y; } or { $s has email $y; };
match $t isa employment; { $t links (employee: $s); } or { $t links (employer: $s); };
# a role variable, and branches that only check what is bound
match $t isa employment; $t links ($role: $s); $s has $k;
  { $role label employment:employee; $k isa name; } or
  { $role label employment:employer; $k isa name; };
```

The first of these answers no row for a `$t` without an employee, where the `try` around
the whole join answered one: ask a second query for those. Two queries, the second for the
instances the first found, never meet the defect.

What a repository and a typed query send does not join in a branch this way: an instance
is selected in a stage before the branches that read it, and a branch reads a player's
key, of which there is one. The shapes are held to that under fresh plans by the tests of
`fundamental_typeql_memory`.

On the [in-process backend](crate::guide::testing#what-differs) the panic is one failed
query: a [`Server`](crate::TypeqlError::Server) error with no code, whose detail starts
with `the in-process TypeDB engine panicked` and, for this defect, names the issue and what
to write. A test that sees it has found a query that would end a server.
