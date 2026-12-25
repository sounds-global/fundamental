Setup: the feature, an app that opens its pools itself, the settings, connecting by hand, TLS
and credentials.

# The feature

TypeDB support is the `typeql` feature of the umbrella crate. It brings this crate in as
`fundamental::typeql`, and gives the migrate binary (the `migrator` feature) its TypeDB
commands:

```toml
[dependencies]
fundamental = { git = "https://github.com/sounds-global/fundamental", features = ["typeql"] }

[dev-dependencies]
# What a test claims, and reclaims, a database of its own with; never in a release build.
fundamental = { git = "https://github.com/sounds-global/fundamental", features = ["typeql-test-support"] }
```

The derives are the umbrella's own (`fundamental::{Entity, Relation, Attribute, Subtypes,
Identifier}`); `typeql!`, `TypeqlRow` and `#[typeql::function]` are under
`fundamental::typeql`. This guide names the crates behind them, `fundamental_macros` and
`fundamental_typeql`, as the crate's own examples do.

The `fun` commands write all of this: `fun new --db typeql` (or `fun add migrations --engine
typeql` in a project that exists) writes the features, the `[apps.<app>.database.typeql]`
settings the app opens its pool from, and the migrate binary; `fun generate model Person --db typeql -f name:String` writes
an entity, `--role employee:Person` makes it a relation, and each is listed in the schema its
migrations are generated from; in a project that declares its `[local]` apexes, `fun local
up` starts a local server holding the database the settings name. A model can as well be written by hand, as
[`modelling`](crate::guide::modelling) shows.

The server is TypeDB 3. The driver and the grammar `typeql!` checks against are pinned to
one version, 3.15.0: run that server.

# In an app

An app built on `fundamental::App` opens its TypeDB pools itself, as it opens its SQL pools.
With the umbrella's `app` and `typeql` features, declaring the database in the app's settings
is all there is to do; nothing is connected by hand:

```toml
[apps.main.database.typeql]
address = "typedb.internal:1729"
database = "library"
tls = "enabled"
username = "app"
password = "${secret:typedb/app}"
```

The app's state takes the pools from what the app is served with, `fundamental::app::Served`:

```text
// apps/main/src/lib.rs
#[derive(Clone)]
pub struct Site {
    typedb: TypeqlConnections,
}

fn site(served: &Served) -> Result<Site, AnyError> {
    // A clone shares the pools. `served.typeql_pool("default")?` is one pool by its domain.
    Ok(Site { typedb: served.typeql_connections().clone() })
}

pub fn app() -> App<Site> {
    fundamental::app!().pages(register_pages).state(site)
}

// In a handler, a job or a subscriber that holds the state:
let books = ctx.state().typedb.repository::<Book>()?;   // routed by `Book`'s domain
let lent = ctx.state().typedb.relations::<Loan>()?;
```

From the `[database.typeql]` section, and each `[database.typeql.<domain>]`, the app:

- **connects every pool before the state is built**, and asks each server for its database,
  so an app whose TypeDB is down or misnamed does not start: the start fails with the pool's
  own error (`TYPEQL_008`, `TYPEQL_015`), logged once with its chain. An app that declares no
  TypeDB section opens nothing, and one built without the `typeql` feature has none of this
  code;
- **applies the TLS rule** [below](#tls) to each connection;
- **leases a credential** for a pool whose `credentials` name `vault_dynamic`, from the one
  vault session all the app's surfaces share, logged in to only when a pool leases. The pool
  is moved onto each new credential while the app serves, under every handle the state
  holds. A vault that cannot be reached, or refuses the lease, stops the start with
  `SERVE_011`, the lease's `TYPEQL_033` kept in its chain;
- **records the pools' work** in the process's metrics registry, so the admin port's
  `/metrics` shows the `fundamental_typeql_*` series of
  [`PrometheusMetrics`](crate::PrometheusMetrics), with the slow-query threshold the settings
  name;
- **probes the default pool** as the readiness probe `typeql` on the admin port, beside
  `sql`;
- **checks without connecting**: `check-config`, which a deploy runs before it restarts,
  refuses a section with no credentials, an address or a CA certificate that cannot be read,
  or a leased credential, naming the connection, and hands a state the pools it would have
  ([`TypeqlConnections::unconnected`](crate::TypeqlConnections::unconnected)). Those pools
  never connect: a state that only keeps them is checked, and one that queries while it is
  built is refused with `TYPEQL_034`, which says the pool only checks configuration. This is
  where TypeDB differs from SQL, whose unconnected pools are lazy and connect on first use:
  a state that must read the database to be built is an awaited one (`App::async_state`),
  which a check does not build.

The app attaches no key manager to its pools, as it attaches none to its SQL pools: a state
whose models hold encrypted fields keeps
`served.typeql_connections().clone().with_key_manager(keys)`
([`operations`](crate::guide::operations)). It does not migrate either, and does not look
for pending migrations when it starts, as it does not for SQL: the app's migrate binary
does, and it opens the same pool with `fundamental::app::typeql_pool(app, "default")`
([`migrations`](crate::guide::migrations)).

# Connecting by hand

Outside an app (a library, a tool, a binary that is not served) the pool is connected by
hand. A [`TypeqlConfig`](crate::TypeqlConfig) names one database on one server, and a
[`TypeqlPool`](crate::TypeqlPool) is the handle on it. The database must exist: connecting
to one that does not is refused as [`TypeqlError::Config`](crate::TypeqlError::Config).

```rust,no_run
use std::time::Duration;

use fundamental_typeql::{TypeqlConfig, TypeqlError, TypeqlPool};

# async fn connect() -> Result<(), TypeqlError> {
let config = TypeqlConfig::new("typedb.internal:1729", "people")
    .with_credentials("app", "…")
    .transaction_timeout(Duration::from_secs(30));
let pool = TypeqlPool::connect(&config).await?;
pool.ping().await?;
# Ok(())
# }
```

A pool is cheap to clone, and every clone shares one connection, which carries every
transaction: there is no pool size to tune.

# TLS

A connection is encrypted unless it is told otherwise.

- [`TypeqlConfig::new`](crate::TypeqlConfig::new) verifies the server against the system's
  trust roots; [`tls_ca_cert`](crate::TypeqlConfig::tls_ca_cert) verifies it against a CA
  certificate of your own.
- [`TypeqlConfig::development`](crate::TypeqlConfig::development) is unencrypted, for a
  server on this machine only.

In settings the posture is the `tls` key, and it is honoured as it is safe to: `enabled`
verifies the server, against `tls_ca_cert_path` when one is named; `terminated_upstream`
speaks plain text to a proxy that was declared to encrypt; `disabled` is honoured only in a
debug build, in an environment that allows it, and is encrypted all the same anywhere else.

Settings that name no `tls` are `disabled`, the posture every SQL and CQL connection starts
from too, so the default is one rule whichever way the configuration is built:

| Built from | Local environment, debug build | Anywhere else |
|---|---|---|
| `TypeqlConfig::new` | encrypted | encrypted |
| settings with no `tls` | plain text | encrypted, and a deployed load is refused first |
| `TypeqlConfig::development` | plain text | plain text: never use it there |

A deployed environment (staging, production) refuses to load settings whose TypeDB
connection is `disabled`, naming the connection (`typeql`, `typeql.graph`), so the posture
is always stated there: `enabled`, or `terminated_upstream` behind a proxy that encrypts.

## The TLS provider

The framework is built on one rustls provider, aws-lc-rs. A build with the `typeql` feature
has a second one compiled in: the TypeDB driver speaks gRPC through `tonic` 0.12, which
turns rustls' `ring` feature on, and no feature of the driver turns it off. With two
providers rustls picks neither by itself, so a library that builds a TLS configuration
without naming one (`rustls::ClientConfig::builder()`: the driver itself does) panics
unless a provider was installed for the process.

The framework installs aws-lc-rs, with
[`install_tls_provider`](crate::install_tls_provider), wherever TypeDB starts being used:

- when a connection is opened, by an app, by
  [`TypeqlPool::connect`](crate::TypeqlPool::connect) or by the migration binary;
- when an app built with the `typeql` feature starts serving, before it opens anything;
- when a test opens a memory database (`MemoryTypedb::new`), so a test finds what
  production does.

So an app, its migration binary and its tests need nothing, and neither does anything the
framework itself dials: its HTTP, SQL, NATS, YCQL and WebSocket clients each name
aws-lc-rs or install it, whether or not TypeDB was used first. A binary of your own that
speaks TLS through another library that names no provider, before it opens a TypeDB
connection, calls `fundamental::typeql::install_tls_provider()` at the top of `main`. A provider the binary installed itself is never replaced: it stays the
one of the process, and the driver's connections then use it too.

`fundamental`'s `typeql-memory` feature compiles `ring` in a second way (the engine reports
through `sentry` over `ureq` 2), in test builds only, and opening the memory database is
what installs the provider there.

# Settings

Connections are declared in settings and read by `fundamental_config`. The unnamed
connection is `[database.typeql]`; each named one is `[database.typeql.<domain>]`. An app
writes both under its own name, `[apps.<app>.database.typeql]`:

```toml
[database.typeql]
address = "typedb.internal:1729"   # default "localhost:1729"
database = "people"                # default "app"
tls = "enabled"                    # "enabled" | "terminated_upstream" | "disabled" (the default, local only)
tls_ca_cert_path = "/etc/typedb/ca.pem"
username = "app"
password = "${secret:typedb/app}"
request_timeout_secs = 30          # connecting, and opening a transaction
transaction_timeout_secs = 60      # absent: the server's own limit
schema_lock_timeout_secs = 10      # absent: the server's own limit
slow_query_threshold_ms = 1000

[database.typeql.graph]
address = "typedb.internal:1729"
database = "graph"
tls = "enabled"

# A leased credential: the username and password above are ignored, and Vault mints both.
[database.typeql.graph.credentials]
source = "vault_dynamic"
mount = "database"
role = "app-typeql"
```

An unknown key is refused when the settings load, not dropped.

[`TypeqlConnections`](crate::TypeqlConnections) connects every declared database and routes
each model to its own. A served app holds one already, `served.typeql_connections()`; the
example below builds one by hand. A model that names no connection is stored through the unnamed one;
`#[entity(domain = "graph")]` (or `#[relation(domain = "graph")]`) names another, and
`#[entity(connection = Type)]` names it by a typed
[`Connection`](fundamental_core::model::Connection), as the SQL and CQL derives do.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_config::FundamentalConfig;
use fundamental_core::Environment;
use fundamental_macros::Entity;
use fundamental_secrets::VaultClient;
use fundamental_typeql::TypeqlConnections;

/// Stored in the `graph` database, not the default one.
#[derive(Entity, Debug, PartialEq)]
#[entity(domain = "graph")]
struct Device {
    #[entity(id)]
    id: String,
}

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let config = FundamentalConfig::new(Environment::Development);
let vault = VaultClient::from_settings(&config.secrets).await?;
let connections =
    TypeqlConnections::from_settings(&config.database, config.environment, vault.as_ref())
        .await?;

let people = connections.repository::<Person>()?; // `[database.typeql]`
let devices = connections.repository::<Device>()?; // `[database.typeql.graph]`
let graph = connections.pool_for_domain("graph")?;
# let _ = (people, devices, graph);
# Ok(())
# }
```

A model whose domain has no connection is refused when its pool is asked for, as
[`TypeqlError::Config`](crate::TypeqlError::Config) naming the domain.

# Credentials

- **Static**: `username` and `password` in the settings. The password is redacted when
  the settings are serialized; a
  [`TypeqlConfig`](crate::TypeqlConfig) holds both as
  [`SecretString`](fundamental_core::secrets::SecretString)s, redacted in `Debug`.
- **Leased**: `credentials.source = "vault_dynamic"` has Vault mint a user for the app. A
  served app leases it from its own vault session; by hand,
  [`TypeqlConnections::from_settings`](crate::TypeqlConnections::from_settings) needs the
  Vault client. A vault that gives no credential is
  [`TypeqlError::CredentialUnleased`](crate::TypeqlError::CredentialUnleased)
  (`TYPEQL_033`). When the lease rotates, the pool reconnects under every handle already
  taken out of the registry: a repository held since start-up serves on the new credential,
  and a transaction open at that moment finishes on the old one. See [`operations`](crate::guide::operations).

On shutdown, [`TypeqlConnections::close`](crate::TypeqlConnections::close) closes every
pool and revokes the leases they ran on. A served app does not call it, as it does not close
its SQL pools: its connections end with the process, and a leased credential with its lease.
