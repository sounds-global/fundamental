//! How a transaction of the memory TypeDB lives: what it sees, what it keeps, how it ends.

mod support;

use std::{path::PathBuf, thread};

use fundamental_typeql_memory::{MemoryError, MemoryTransaction, MemoryTypedb, TransactionKind};
use support::{GRAPH, database, graph, read, rows, strings};

/// The database directories of this process: nextest gives every test a process of its own.
fn directories() -> Vec<PathBuf> {
    let prefix = format!("fundamental-typeql-memory-{}-", std::process::id());
    let mut found = Vec::new();
    for base in [PathBuf::from("/dev/shm"), std::env::temp_dir()] {
        let Ok(entries) = std::fs::read_dir(base) else {
            continue;
        };
        let names = entries
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix));
        found.extend(names.map(|entry| entry.path()));
    }
    found
}

#[test]
fn a_rollback_leaves_nothing_and_the_transaction_usable() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "gone";"#, &[])
        .unwrap();

    write.rollback().unwrap();

    assert!(rows(&mut write, r#"match $n isa node, has name "gone";"#).is_empty());
    write
        .query(r#"insert $n isa node, has name "kept";"#, &[])
        .unwrap();
    write.commit().unwrap();
    let names = strings(
        &read(&database, "match $n isa node, has name $name; sort $name;"),
        "name",
    );
    assert_eq!(names, ["a", "b", "c", "d", "kept"]);
}

#[test]
fn a_schema_rollback_drops_the_defined_types() {
    let database = graph();
    let mut schema = database.begin(TransactionKind::Schema).unwrap();
    schema.query("define entity extra;", &[]).unwrap();

    schema.rollback().unwrap();

    assert!(!schema.schema().unwrap().contains("extra"));
}

#[test]
fn a_transaction_dropped_without_a_commit_leaves_nothing() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "gone";"#, &[])
        .unwrap();
    drop(write);

    assert_eq!(read(&database, "match $n isa node;").len(), 4);
}

#[test]
fn a_transaction_sees_its_own_writes_before_it_commits() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "mine";"#, &[])
        .unwrap();

    assert_eq!(rows(&mut write, "match $n isa node;").len(), 5);
    assert_eq!(read(&database, "match $n isa node;").len(), 4);
}

#[test]
fn a_read_transaction_refuses_a_write_and_stays_open() {
    let database = graph();
    let mut transaction = database.begin(TransactionKind::Read).unwrap();

    let error = transaction
        .query(r#"insert $n isa node, has name "e";"#, &[])
        .unwrap_err();

    assert_eq!(error.code(), "TSV9");
    assert!(matches!(error, MemoryError::Refused { .. }), "{error:?}");
    assert_eq!(rows(&mut transaction, "match $n isa node;").len(), 4);
}

#[test]
fn a_schema_query_outside_a_schema_transaction_is_refused_and_the_transaction_stays_open() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();

    let error = write.query("define entity extra;", &[]).unwrap_err();

    assert_eq!(error.code(), "TSV8");
    write
        .query(r#"insert $n isa node, has name "e";"#, &[])
        .unwrap();
    write.commit().unwrap();
}

#[test]
fn a_read_transaction_cannot_be_committed() {
    let database = graph();
    let transaction = database.begin(TransactionKind::Read).unwrap();

    assert_eq!(transaction.commit().unwrap_err().code(), "TSV2");
}

#[test]
fn rolling_back_a_read_transaction_is_refused_and_closes_it() {
    let database = graph();
    let mut transaction = database.begin(TransactionKind::Read).unwrap();

    assert_eq!(transaction.rollback().unwrap_err().code(), "TSV3");
    assert!(!transaction.is_open());
}

#[test]
fn a_transaction_does_not_see_a_later_commit() {
    let database = graph();
    let mut early = database.begin(TransactionKind::Read).unwrap();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "late";"#, &[])
        .unwrap();
    write.commit().unwrap();

    assert_eq!(rows(&mut early, "match $n isa node;").len(), 4);
    assert_eq!(read(&database, "match $n isa node;").len(), 5);
}

#[test]
fn a_schema_transaction_also_writes_data() {
    let database = MemoryTypedb::new().unwrap();
    let mut schema = database.begin(TransactionKind::Schema).unwrap();
    schema.query(GRAPH, &[]).unwrap();
    schema
        .query(r#"insert $n isa node, has name "first";"#, &[])
        .unwrap();
    schema.commit().unwrap();

    assert_eq!(
        strings(
            &read(&database, "match $n isa node, has name $name;"),
            "name"
        ),
        ["first"]
    );
}

#[test]
fn a_commit_with_no_change_succeeds() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    rows(&mut write, "match $n isa node;");

    write.commit().unwrap();
}

#[test]
fn the_schema_lists_the_types_and_the_functions() {
    let database = graph();
    let transaction = database.begin(TransactionKind::Read).unwrap();

    let schema = transaction.schema().unwrap();

    assert!(schema.starts_with("define"), "{schema}");
    for part in [
        "attribute name,\n value string;",
        "entity node,\n  owns age @card(0..1),\n  owns name @key,\n  owns nick @card(0..2),",
        "relation link,\n  relates dst,\n  relates src;",
        "fun reachable_from($from: node) -> { node }:",
    ] {
        assert!(schema.contains(part), "no {part:?} in:\n{schema}");
    }
}

#[test]
fn the_schema_of_an_empty_database_defines_nothing() {
    let database = MemoryTypedb::new().unwrap();

    let schema = database
        .begin(TransactionKind::Read)
        .unwrap()
        .schema()
        .unwrap();

    assert_eq!(schema, "define");
}

#[test]
fn a_transaction_reports_its_kind() {
    let database = graph();

    for kind in [
        TransactionKind::Read,
        TransactionKind::Write,
        TransactionKind::Schema,
    ] {
        let transaction = database.begin(kind).unwrap();
        assert_eq!(transaction.kind(), kind);
        assert!(transaction.is_open());
    }
}

#[test]
fn two_databases_in_one_process_share_nothing() {
    let (with_graph, empty) = (graph(), database("define entity other;"));

    assert_eq!(read(&with_graph, "match $n isa node;").len(), 4);
    let mut transaction = empty.begin(TransactionKind::Read).unwrap();
    assert_eq!(
        transaction
            .query("match $n isa node;", &[])
            .unwrap_err()
            .code(),
        "INF2"
    );
    assert_eq!(directories().len(), 2);
}

#[test]
fn a_clone_is_the_same_database() {
    let database = graph();
    let clone = database.clone();
    drop(database);

    assert_eq!(read(&clone, "match $n isa node;").len(), 4);
    assert_eq!(directories().len(), 1);
}

#[test]
fn the_directory_is_removed_when_the_last_handle_is_dropped() {
    let database = graph();
    let transaction = database.begin(TransactionKind::Read).unwrap();
    let directory = directories();
    assert_eq!(directory.len(), 1);
    assert!(directory[0].is_dir());

    drop(database);
    assert!(
        directory[0].is_dir(),
        "an open transaction keeps the database"
    );
    drop(transaction);

    assert_eq!(directories(), Vec::<PathBuf>::new());
}

#[test]
fn a_transaction_moves_to_another_thread() {
    let database = graph();
    let mut transaction: MemoryTransaction = database.begin(TransactionKind::Write).unwrap();

    let found = thread::spawn(move || {
        transaction
            .query(r#"insert $n isa node, has name "threaded";"#, &[])
            .unwrap();
        transaction.commit().unwrap();
    });
    found.join().unwrap();

    assert_eq!(read(&database, "match $n isa node;").len(), 5);
}

#[test]
fn databases_opened_from_many_threads_at_once_do_not_collide() {
    let handles: Vec<_> = (0..8)
        .map(|_| {
            thread::spawn(|| {
                let database = graph();
                read(&database, "match $n isa node;").len()
            })
        })
        .collect();

    let counts: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();

    assert_eq!(counts, [4; 8]);
    assert_eq!(directories(), Vec::<PathBuf>::new());
}
