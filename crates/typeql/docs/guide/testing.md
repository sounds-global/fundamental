Testing: a real server for tests, one database a test.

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

> **Coming in this release.** An in-process test backend (`fundamental_typeql_memory`, the
> umbrella's `typeql-memory` feature) is being built and is not described yet. This section
> will say how a test gets a pool with no server and no Docker, and what the in-process
> engine does and does not cover. Until then, every TypeDB test uses the container fixture
> above.

# Unit tests that need no database

Much of a model is checked without one, and such a test is fast:

- a model's schema is `Person::TYPE.to_string()`;
- a typed query's TypeQL is [`to_query`](crate::EntityQuery::to_query);
- a `typeql!` query's text is `to_typeql()`, and its values `bindings()`;
- a function's definition is `name::definition()`;
- the migration test, `the_models_are_their_migrations`, needs no database either.
