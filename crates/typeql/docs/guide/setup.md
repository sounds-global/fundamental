Setup: the feature, the settings, connecting, TLS and credentials.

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
settings and the migrate binary; `fun generate model Person --db typeql -f name:String` writes
an entity, `--role employee:Person` makes it a relation, and each is listed in the schema its
migrations are generated from; in a project that declares its `[local]` apexes, `fun local
up` starts a local server holding the database the settings name. A model can as well be written by hand, as
[`modelling`](crate::guide::modelling) shows.

The server is TypeDB 3. The driver and the grammar `typeql!` checks against are pinned to
one version, 3.15.0: run that server.

# Connecting

A [`TypeqlConfig`](crate::TypeqlConfig) names one database on one server, and a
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

# Settings

In an app, connections are declared in its settings and read by `fundamental_config`. The
unnamed connection is `[database.typeql]`; each named one is `[database.typeql.<domain>]`:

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
each model to its own. A model that names no connection is stored through the unnamed one;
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
- **Leased**: `credentials.source = "vault_dynamic"` has Vault mint a user for the app, and
  [`TypeqlConnections::from_settings`](crate::TypeqlConnections::from_settings) needs the
  Vault client. When the lease rotates, the pool reconnects under every handle already
  taken out of the registry: a repository held since start-up serves on the new credential,
  and a transaction open at that moment finishes on the old one. See [`operations`](crate::guide::operations).

On shutdown, [`TypeqlConnections::close`](crate::TypeqlConnections::close) closes every
pool and revokes the leases they ran on.
