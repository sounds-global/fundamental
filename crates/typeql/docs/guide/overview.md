The guide to TypeDB in Fundamental: from a first model to a migrated, observed database.

The reference is the rustdoc of each item; this guide is the path through it. Every sample
is compiled with the crate's doctests. Most are excerpts of one worked example,
`crates/typeql/examples/people_and_companies`, whose tour runs against a real server in
`crates/typeql/tests/the_guide_examples_hold.rs`:

```sh
docker run -d -p 1729:1729 typedb/typedb:3.15.0
cargo run --example people_and_companies -p fundamental_typeql
```

The samples of soft delete, encrypted fields and the in-process test backend declare models
of their own, and are run by the doctests with no server, on TypeDB's engine inside the
process ([`testing`]).

# When to choose TypeDB

Fundamental stores models in three engines, and an app may use all of them at once: each
model names its engine by the derive it carries.

| Choose | When the data is | Because |
|---|---|---|
| SQL (`#[derive(Model)]`, `#[model(sql)]`) | rows that change together: accounts, orders, ledgers | distributed relational transactions over tables |
| CQL (`#[derive(Model)]`, `#[model(cql)]`) | written fast and read by a known key: events, time series, counters | wide-column partitions, tunable consistency, no joins |
| TypeDB (`#[derive(Entity)]`, `#[derive(Relation)]`) | things and what ties them: who works where, who may see what, what depends on what | relations are first-class, with named roles and any number of players; types inherit; a query follows relations to any depth, and a function may recurse |

TypeDB is the engine for a domain whose questions are about connections. Its schema says
more than a table can: a role is played only by the types that declare it, a cardinality
is held at every commit, and a subtype is everything its supertype is. What it is not is a
place for the framework's own bookkeeping, or for bulk rows nobody relates to anything.

# The pages

1. [`setup`]: the feature, the app that opens its pools itself from the `[database.typeql]`
   settings, named connections, connecting by hand, TLS and credentials.
2. [`modelling`]: entities, attributes, keys, cardinality, constraints, relations and their
   roles, inheritance, typed ids, soft delete, encrypted fields, and what the compiler
   catches.
3. [`repositories`]: storing and reading entities and relations, transactions, and soft
   delete.
4. [`queries`]: typed queries: filters, traversals, joins, sorting, paging, aggregates and
   groups, and what they ask of soft-deleted and encrypted data.
5. [`hand_written`]: TypeQL written by hand with `typeql!`, typed answers, and functions.
6. [`migrations`]: the models as the schema: generating, applying and checking migrations.
7. [`operations`]: metrics, slow queries, tracing, timeouts, credential rotation and health.
8. [`testing`]: TypeDB's engine inside the test process, or a real server in a container,
   one database a test.
9. [`errors`]: every error code, what it means and what to do.
10. [`coming_from_sql_and_cql`]: what maps to what, and what is different on purpose.
