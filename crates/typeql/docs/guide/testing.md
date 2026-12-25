Testing: TypeDB's engine in the test process, or a real server, one database a test.

There are two fixtures, and both hand a test a [`TypeqlPool`](crate::TypeqlPool) on an empty
database of its own, so the test's body is the same on either:

| | Is | Needs | Use it for |
|---|---|---|---|
| [the in-process backend](#without-a-server-the-in-process-backend) | TypeDB's own engine, run inside the test process | nothing: no server, no Docker | an app's tests, by default |
| [the container fixture](#the-container-fixture) | the pinned server, in Docker | Docker | what only a server has: the network, TLS, users, several processes |

# The container fixture

`fundamental_test_containers`, with its `typeql` feature, runs the pinned TypeDB image
(`typedb/typedb:3.15.0`) in Docker. One server is shared by every test binary and left
running between runs, so only the first test pays for its start. Each test takes a
database of its own on it, deleted when the test ends, so tests run in parallel and never
see each other's data.

```toml
[dev-dependencies]
fundamental_test_containers = { git = "https://github.com/sounds-global/fundamental", features = ["typeql"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use std::collections::BTreeSet;
use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};

// #[tokio::test(flavor = "multi_thread")]
async fn a_person_is_stored() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let pool = database.pool();
    // The relations a person plays roles in are defined with it, whole.
    pool.definition()
        .entity::<Person>()
        .entity::<Company>()
        .relation::<Employment>()
        .relation::<Contract>()
        .define()
        .await
        .expect("defined");

    let ada = Person {
        id: PersonId("ada".to_owned()),
        name: "Ada".to_owned(),
        email: Email("ada@example.com".to_owned()),
        nickname: None,
        skills: BTreeSet::new(),
        age: Some(36),
    };
    let people = pool.repository::<Person>();
    people.insert(&ada).await.expect("stored");
    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada));
}
```

- `TypedbServer::shared` brings the server up on first use.
- `TypeqlDatabase::mint` creates an empty database with a name of its own; `pool()` is a pool on it, `config()`
  the config to connect another, `name()` its name. Keep the value alive for the length of
  the test: dropping it deletes the database.
- A database a killed run left behind is removed by a later run, once it is old enough.

Run the test on a multi-threaded runtime (`flavor = "multi_thread"`), as every container
test of this repository does: the database is deleted when the fixture is dropped.

## The schema of a test

Declare what the test uses, directly: [`define`](crate::TypeqlPool::define) for one
entity, or [`definition()`](crate::TypeqlPool::definition) for several models together, in
any order. An entity that plays a role is defined by either: the relation is declared with
it, just enough to exist (`relation employment, relates employee;`), until the relation's
own definition completes it. A test that stores the relation defines the relation too. To test the migrations themselves, apply them to the minted database, as the
guide's own test does:

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
// #[tokio::test(flavor = "multi_thread")]
async fn the_migrations_make_the_models() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let pool = database.pool();

    let applied = domain::migrations().apply(pool).await.expect("applied");
    assert_eq!(applied, ["0001_init"]);
    let again = domain::migrations().apply(pool).await.expect("asked again");
    assert_eq!(again, Vec::<String>::new(), "a file runs exactly once");
    let drift = domain::migrations().drift(pool).await.expect("compared");
    assert!(drift.is_empty(), "the database is what the models declare");
}
```

## Keeping container tests out of the fast run

A test that starts a container is slow, and in this repository its binary is listed in
`.config/nextest.toml` so the default profile skips it; it is run by name:

```sh
cargo nextest run -p fundamental_typeql --test the_guide_examples_hold --ignore-default-filter
```

## Without the container crate

The `test-support` feature of this crate (`typeql-test-support` on the umbrella) holds the
pieces the fixture is made of, for a harness of your own: `test_node_config` (a config for
a local test server), `ReclaimedDatabase` (a database dropped with its guard),
`drop_test_database` and `drop_stale_test_databases`. They are compiled only in a debug
build, so none of it reaches a release.

## One caution

TypeDB 3.15.0 crashes on a query that compares two literals, such as `1 == 0;`, and takes
every other test's database with it. A pool and a transaction never send one: it is refused
first, as [`hand_written`](crate::guide::hand_written) says. Only a test that calls a
[`Backend`](crate::Backend) directly, under the pool, can still send it: never do that on
the shared server.

# Without a server: the in-process backend

`fundamental_typeql_memory` runs TypeDB inside the test process. It is no imitation: the
queries are parsed, planned and executed by the engine crates of TypeDB 3.15.0, the version
of the driver and of the image the container fixture starts, over a store that lives in
memory. A test needs no server and no Docker, a database opens in about a hundredth of a
second, and everything written against a pool runs on it unchanged: repositories, relations,
typed queries, `typeql!`, functions, transactions and migrations.

It is the umbrella's `typeql-memory` feature (the crate is then
`fundamental::typeql_memory`). Turn it on for tests only: it builds the engine from source,
and a memory database forgets everything when it is dropped.

```toml
[dev-dependencies]
fundamental = { git = "https://github.com/sounds-global/fundamental", features = ["typeql-memory"] }
tokio = { version = "1", features = ["macros", "rt"] }
```

`MemoryTypedb::new()` opens one empty database, and `pool()` is a pool on it. Two of them
share nothing, so every test takes its own and tests run in parallel. This sample is run
with the crate's doctests, with no server:

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use std::collections::BTreeSet;
use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlResult};
use fundamental_typeql_memory::MemoryTypedb;

/// What the application does, written against a pool.
async fn hire(pool: &TypeqlPool, person: &Person, employer: &CompanyId) -> TypeqlResult<u64> {
    let hired = Employment {
        employee: person.id.clone(),
        employer: employer.clone(),
        since: 2024,
        title: None,
    };
    pool.transaction(async |tx| {
        tx.repository::<Person>().insert(person).await?;
        let employments = tx.relations::<Employment>();
        employments.insert(&hired).await?;
        employments.count().await
    })
    .await
}

// #[tokio::test]
async fn a_hire_stores_the_person_and_the_employment() -> TypeqlResult<()> {
    let pool = MemoryTypedb::new()?.pool();
    let applied = domain::migrations().apply(&pool).await.expect("applied");
    assert_eq!(applied, ["0001_init"]);
    let acme = Company {
        id: CompanyId("acme".to_owned()),
        name: "Acme".to_owned(),
        email: None,
    };
    pool.repository::<Company>().insert(&acme).await?;
    let dora = Person {
        id: PersonId("dora".to_owned()),
        name: "Dora".to_owned(),
        email: Email("dora@example.com".to_owned()),
        nickname: None,
        skills: BTreeSet::new(),
        age: Some(41),
    };

    assert_eq!(hire(&pool, &dora, &acme.id).await?, 1);

    assert_eq!(pool.repository::<Person>().find(&dora.id).await?, Some(dora.clone()));
    assert_eq!(head_count(&pool, &acme).await?, 1);
    // A refusal is the server's: the same variant, with the same code.
    let again = hire(&pool, &dora, &acme.id).await;
    assert!(matches!(again, Err(TypeqlError::UniqueViolation { .. })));
    Ok(())
}
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> TypeqlResult<()> {
#     a_hire_stores_the_person_and_the_employment().await
# }
```

- A test's schema is declared as on a server: by the migrations, as here, or directly with
  [`define`](crate::TypeqlPool::define) and [`definition()`](crate::TypeqlPool::definition).
- An app that routes its models by domain takes `MemoryTypedb::connections`, which gives
  the default connection and each named one a database of its own:
  `MemoryTypedb::connections(["graph"])?` is a
  [`TypeqlConnections`](crate::TypeqlConnections).
- An app under test builds its state from a `fundamental::app::Served`, as it does when it
  serves. A test hands that `Served` the memory connections in place of the ones a serve
  opens, with `Served::with_typeql`, and calls the function the app gives to `App::state`:
  `site(&Served::new(settings, sql, Vec::new()).with_typeql(MemoryTypedb::connections([])?))`.
  Nothing is connected, and the state's repositories run on the engine in the test process.
- Code that needs the seam under a pool takes `MemoryTypedb::backend()`, a `MemoryBackend`.
- A clone of a `MemoryTypedb`, and every pool taken from it, is the same database. It is
  gone when the last of them, and the last transaction on it, is dropped.
- The engine blocks while it works, so every operation runs on Tokio's blocking pool: a
  test needs a Tokio runtime, of either flavour, and a query cannot be cancelled once it has
  started.
- A pool with a key manager is `MemoryTypedb::new()?.pool().with_key_manager(keys)`, as on a
  server: see [encrypted fields](crate::guide::modelling#encrypted-fields).

## What is the same as on a server, and how that is checked

Every answer, the schema's text, constraints and cardinalities and the moment each is
checked, snapshot isolation, the conflict a second committer meets, the schema lock, timeouts
and every error code: a refusal is the same [`TypeqlError`](crate::TypeqlError) variant with
the same server code. What a server adds around its engine, its transaction service, the
crate follows: a failed write ends its transaction, a schema query needs a schema
transaction, a read transaction is not committed, and each is refused with the server's code.

That is held by tests, not by intent:

- **Shared case lists.** The behaviour of repositories, relations, inheritance, typed
  queries, hand-written TypeQL, soft delete, encrypted fields, transaction limits and
  migrations is written once, as cases that take a pool. The test binaries
  `an_entity_is_stored_in_memory` and `an_entity_is_stored_in_typedb` run one list with the
  same assertions, one in process and one on the pinned container, and
  `a_schema_is_migrated_in_memory` and `a_schema_is_migrated_in_typedb` do the same for the
  migrations.
- **A differential test.** `the_engine_and_the_server_agree`, in `fundamental_typeql_memory`,
  replays generated sequences of what the framework sends (writes, reads, typed queries,
  racing transactions) on a memory database and on the container, and compares every answer
  and every error code after every step.
- **One version.** `the_engine_the_driver_and_the_server_are_one_version` fails when the
  engine, the driver and the container image are not the same version of TypeDB.

## What differs

- There are no users, no credentials and no TLS, and one database a `MemoryTypedb`: nothing
  is listed, created or deleted by name.
- There is no network, so nothing fails as a connection fails. A
  [`Connection`](crate::TypeqlError::Connection) error is only what a closed connection or
  an ended transaction answers.
- An instance's token ([`Concept::instance`](crate::Concept::instance)) is the engine's, as
  on a server, but two databases do not give one instance the same token.
- When several ownerships of one instance break their cardinality at once, the commit names
  whichever the engine comes to first, here as on a server. The code the error is classified
  by, `CNT5`, is the same.
- A query on which the engine panics is one failed query here, a
  [`Server`](crate::TypeqlError::Server) error with no code, where a server goes down. A
  pool never sends one known case, a comparison of two literals: see
  [the caution above](#one-caution). The other, a `try` block or an `or` branch that joins,
  is sent: its error names the defect and what to write instead, see
  [`operations`](crate::guide::operations#known-typedb-defects).
- The first build compiles RocksDB from source: it needs a C++ compiler and `libclang`, and
  takes minutes. Later builds reuse it.
- A database is a directory, in `/dev/shm` where the system has one and in the temporary
  directory otherwise, removed when the database is dropped. A test process that is killed
  (a timeout, `Ctrl-C`, an abort) drops nothing and leaves its directories behind, under
  names that start with `fundamental-typeql-memory-`. On Linux the next test process
  removes them: a name says which process made the directory, and the first database a
  process opens sweeps those whose process no longer exists, in `/dev/shm` and in the
  temporary directory. A directory of a running process is never touched, so test
  processes run side by side. Elsewhere (macOS, Windows) nothing tells whether a process
  still runs and nothing is swept: the directories are in the temporary directory, which
  the system clears.

## When to use the container still

- For what the in-process backend has none of: connecting, TLS, credentials and their
  rotation, [`DriverBackend`](crate::DriverBackend)'s administration of databases and
  users, and several processes on one database (instances that apply migrations at once).
- For a last check before a release that the server, the driver and the network between
  them carry what the tests saw in process.

A suite can run on both: write each case as a function that takes a pool, and call it from
a test of each fixture, as this crate's own suites do.

# Unit tests that need no database

Much of a model is checked without one, and such a test is fast:

- a model's schema is `Person::TYPE.to_string()`;
- a typed query's TypeQL is [`to_query`](crate::EntityQuery::to_query);
- a `typeql!` query's text is `to_typeql()`, and its values `bindings()`;
- a function's definition is `name::definition()`;
- the migration test, `the_models_are_their_migrations`, needs no database either.
