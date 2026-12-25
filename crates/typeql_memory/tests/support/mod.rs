//! What every test of the memory TypeDB starts from: a database with a schema, and a query's
//! rows or documents with the failure spelled out.

#![allow(
    dead_code,
    reason = "each test binary uses its own part of the helpers"
)]

use fundamental_core::model::typeql::Value;
use fundamental_typeql_memory::{
    Answer, MemoryError, MemoryTransaction, MemoryTypedb, Row, TransactionKind,
};
use serde_json::Value as Json;

/// Nodes with a key, an optional age and up to two nicknames, linked into a graph, and a
/// recursive function over the links.
pub const GRAPH: &str = r"define
  attribute name value string;
  attribute age value integer;
  attribute nick value string;
  entity node, owns name @key, owns age @card(0..1), owns nick @card(0..2),
    plays link:src, plays link:dst;
  relation link, relates src, relates dst;
  fun reachable_from($from: node) -> { node }:
    match
      { $l isa link, links (src: $from, dst: $to); } or
      { $l2 isa link, links (src: $from, dst: $mid); let $to in reachable_from($mid); };
    return { $to };
";

/// A new database with `schema` committed.
pub fn database(schema: &str) -> MemoryTypedb {
    let database = MemoryTypedb::new().expect("a database opens");
    let mut transaction = database
        .begin(TransactionKind::Schema)
        .expect("a schema transaction begins");
    transaction
        .query(schema, &[])
        .expect("the schema is defined");
    transaction.commit().expect("the schema commits");
    database
}

/// A database with [`GRAPH`] and four nodes: `a → b → c → a`, a cycle, and `c → d`. Node `a`
/// is 1 with the nickname `ay`, `b` is 2, `c` is 3 and `d` has no age.
pub fn graph() -> MemoryTypedb {
    let database = database(GRAPH);
    let mut write = database
        .begin(TransactionKind::Write)
        .expect("a write transaction begins");
    for (name, age) in [("a", 1), ("b", 2), ("c", 3)] {
        let given = [("name", text(name)), ("age", Value::Integer(age))];
        let query = "given $name: string, $age: integer; insert $n isa node, has name == $name, has age == $age;";
        write.query(query, &given).expect("a node is inserted");
    }
    write
        .query(r#"insert $n isa node, has name "d";"#, &[])
        .expect("node d is inserted");
    write
        .query(
            r#"match $n isa node, has name "a"; insert $n has nick "ay";"#,
            &[],
        )
        .expect("a nickname");
    for (from, to) in [("a", "b"), ("b", "c"), ("c", "a"), ("c", "d")] {
        let query = "given $from: string, $to: string;
            match $x isa node, has name == $from; $y isa node, has name == $to;
            insert $l isa link, links (src: $x, dst: $y);";
        write
            .query(query, &[("from", text(from)), ("to", text(to))])
            .expect("a link is inserted");
    }
    write.commit().expect("the graph commits");
    database
}

/// A string value.
pub fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// The rows `query` answers.
pub fn rows(transaction: &mut MemoryTransaction, query: &str) -> Vec<Row> {
    match transaction.query(query, &[]) {
        Ok(Answer::Rows(rows)) => rows,
        other => panic!("expected rows of {query}, got {other:?}"),
    }
}

/// The rows `query` answers in a new read transaction.
pub fn read(database: &MemoryTypedb, query: &str) -> Vec<Row> {
    rows(
        &mut database
            .begin(TransactionKind::Read)
            .expect("a read transaction begins"),
        query,
    )
}

/// The documents `query` answers in a new read transaction.
pub fn documents(database: &MemoryTypedb, query: &str) -> Vec<Json> {
    let mut transaction = database
        .begin(TransactionKind::Read)
        .expect("a read transaction begins");
    match transaction.query(query, &[]) {
        Ok(Answer::Documents(documents)) => documents,
        other => panic!("expected documents of {query}, got {other:?}"),
    }
}

/// The strings bound to `variable`, one per row, in the rows' order.
pub fn strings(rows: &[Row], variable: &str) -> Vec<String> {
    rows.iter()
        .map(|row| match row.value(variable) {
            Some(Value::String(string)) => string.clone(),
            other => panic!("${variable} is not a string: {other:?}"),
        })
        .collect()
}

/// The failure of `query` in a new write transaction, and the failure of the commit when the
/// query itself is taken.
pub fn write_failure(
    database: &MemoryTypedb,
    query: &str,
) -> (Option<MemoryError>, Option<MemoryError>) {
    let mut write = database
        .begin(TransactionKind::Write)
        .expect("a write transaction begins");
    match write.query(query, &[]) {
        Err(error) => (Some(error), None),
        Ok(_) => (None, write.commit().err()),
    }
}
