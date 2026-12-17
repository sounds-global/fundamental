//! What [`MemoryDatabase::apply_migrations`] records: which migrations ran, and which tables
//! they leave.

use fundamental_sql_memory::MemoryDatabase;

#[test]
fn a_dropped_table_is_gone_and_a_renamed_one_goes_by_its_new_name() {
    let database = MemoryDatabase::new();

    database
        .apply_migrations(&[
            (
                "0001_tables",
                "CREATE TABLE public.kept (id UUID); CREATE TABLE dropped (id UUID); \
                 CREATE TABLE \"old\" (id UUID);",
            ),
            (
                "0002_reshape",
                "DROP TABLE IF EXISTS dropped; ALTER TABLE IF EXISTS \"old\" RENAME TO new;",
            ),
        ])
        .expect("apply");

    assert_eq!(database.tables(), ["kept", "new"]);
}

#[test]
fn a_clone_shares_the_record() {
    let database = MemoryDatabase::new();
    let clone = database.clone();

    clone
        .apply_migrations(&[("0001_a", "CREATE TABLE a (id UUID);")])
        .expect("apply");

    assert_eq!(database.applied_migrations(), ["0001_a"]);
}
