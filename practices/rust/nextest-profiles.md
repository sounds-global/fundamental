# Nextest profiles: which tests run where

`.config/nextest.toml` decides which test binaries a lane runs. The `default` and `agent`
profiles run what needs nothing but the machine; `ci` and `release` run everything
(`default-filter = 'all()'`).

## Use

- A test binary that starts or reaches a container, a real database, a NATS server or a browser
  is excluded from `default` **and** `agent` by its binary id: `binary_id(<package>::<file stem>)`
  in both `default-filter` lines (they are the same text; change both).
- Classify a binary by what it needs, not by its name: it is container-bound when it uses
  `fundamental_test_containers` (`SqlSchema`, `CqlKeyspace`, `NatsServer`, ...) itself or through a
  `mod support;` beside it.
- A container-bound binary on a store also joins the `store-fixtures` test group (at most 4 at
  once, for YugabyteDB catalog writes) in the `[[profile.default.overrides]]` and
  `[[profile.ci.overrides]]` entries, named by the same `binary_id(...)`. A container-free binary
  stays out of the group so it runs at full parallelism.
- So a new container-bound store binary is one `binary_id(...)` term added in four places: both
  `default-filter` lines and both `store-fixtures` override filters. Nextest has no shared filter
  alias, so the four lists stay in step by hand.

```toml
default-filter = 'not (... or binary_id(fundamental_authz::sql_tuple_store) or ...)'

[[profile.ci.overrides]]
filter = '... or binary_id(fundamental_authz::sql_tuple_store)'
test-group = 'store-fixtures'
```

## Avoid

- Excluding a whole package (`package(...)`) when only some of its binaries need a container:
  its fast tests then run in no lane. `fundamental_authz` was excluded this way until #218.
- Forgetting the `agent` profile, or a new container-bound binary: the
  `every_test_that_starts_a_container_or_a_browser_waits_for_release` test in
  `crates/macros/tests/every_slow_test_waits_for_release.rs` fails when a binary that names
  `fundamental_test_containers` (and the other markers it lists) is in neither filter.

## Source

`.config/nextest.toml` and the guard test above, checked 2026-12-10 against cargo-nextest
0.9.143; filter syntax: <https://nexte.st/docs/filtersets/> (the docs as of nextest 0.9.143).
