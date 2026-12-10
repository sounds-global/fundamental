# Conformance cases: one set of tests for every implementation of a seam

When two implementations of one seam must behave alike (a memory store and a SQL store, the
memory repositories and YugabyteDB's), their tests are written once and run against each.

## Use

- Put the cases in a module under the crate's `tests/` folder, as `tests/<name>/mod.rs` so cargo
  does not build it as a binary of its own. Each case is a `pub(crate) async fn` that takes the
  implementation under test, empty, as a generic (`<S: TupleStore>(store: S)` or
  `impl Notes`), and asserts only what comes back through the seam.
- One test binary per implementation includes the module (`mod <name>;`) and runs every case
  against its own fresh value. The binary over a container joins the nextest filters as
  `practices/rust/nextest-profiles.md` says; the binary over memory stays in the default profile.
- Prefer a `macro_rules!` in the module that lists every case once and expands to one
  `#[tokio::test]` per case over a named `async fn` returning a fresh value. A new case is then
  added in one place and every binary runs it, so the implementations cannot drift apart.

```rust
// tests/store_cases/mod.rs
macro_rules! store_cases {
    ($fresh:path) => { $crate::store_cases::store_cases!(@cases $fresh; a_deleted_tuple_is_gone); };
    (@cases $fresh:path; $($case:ident),*) => {
        $( #[tokio::test] async fn $case() { crate::store_cases::$case($fresh().await).await; } )*
    };
}
pub(crate) use store_cases;

// tests/memory_tuple_store.rs
mod store_cases;
async fn fresh() -> MemoryTupleStore { MemoryTupleStore::new(MemoryDatabase::new()) }
store_cases::store_cases!(fresh);
```

## Avoid

- A case that reads how the implementation holds its data (rows, a private model): it then
  cannot run against the other implementation.
- Copying a case into a second binary by hand: the copies drift.
- A macro calling itself by its bare name: inside its own expansion it is not in scope at the
  call site; call it through its path, `$crate::<module>::<macro>!`.

## Source

`crates/sql_memory/tests/support/mod.rs` (one `pub async fn` per case, run by
`memory_conformance.rs` and `ysql_conformance.rs`) and `crates/authz/tests/store_cases/mod.rs`,
checked 2026-12-10 on Rust 1.96.
