//! Compile-fail guard: a capability the memory database lacks is absent, not refused at run time.

/// `MemoryTransaction` does not implement [`fundamental_db::Savepoints`], so `tx.savepoint()`
/// does not compile.
#[test]
fn a_memory_transaction_keeps_no_savepoints() {
    trybuild::TestCases::new().compile_fail("tests/compile_fail/no_savepoint.rs");
}
