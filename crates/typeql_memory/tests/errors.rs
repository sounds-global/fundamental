//! The engine's own error codes, and what each failure does to the transaction.

mod support;

use fundamental_typeql_memory::{MemoryError, TransactionKind};
use support::{database, graph, rows, text, write_failure};

const CHECKED: &str = r#"define
  attribute email value string @regex("^.+@.+$");
  attribute score value integer @range(0..100);
  attribute colour value string @values("red", "green");
  entity player, owns email, owns score, owns colour;"#;

#[test]
fn a_duplicate_key_is_cnt9_at_the_query_and_closes_the_transaction() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();

    let error = write
        .query(r#"insert $n isa node, has name "a";"#, &[])
        .unwrap_err();

    assert_eq!(error.code(), "CNT9");
    assert_eq!(
        error.chain(),
        ["QEX14", "PEX6", "WEX1", "COW5", "DVL9", "CNT9"]
    );
    assert!(
        error
            .to_string()
            .starts_with("[CNT9] Constraint '@unique' has been violated"),
        "{error}"
    );
    assert!(!write.is_open());
}

#[test]
fn a_transaction_closed_by_a_failed_write_refuses_every_further_operation() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "a";"#, &[])
        .unwrap_err();
    let closed = MemoryError::Closed {
        reason: "a write query failed with CNT9".to_owned(),
    };

    assert_eq!(write.query("match $n isa node;", &[]).unwrap_err(), closed);
    assert_eq!(write.schema().unwrap_err(), closed);
    assert_eq!(write.rollback().unwrap_err(), closed);
    assert_eq!(closed.code(), "TSV12");
    assert_eq!(
        closed.to_string(),
        "the transaction is closed: a write query failed with CNT9"
    );
    assert_eq!(write.commit().unwrap_err(), closed);
}

#[test]
fn a_write_the_engine_half_applied_is_not_committed() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(
            r#"insert $n isa node, has name "new"; $m isa node, has name "a";"#,
            &[],
        )
        .unwrap_err();
    drop(write);

    let names = support::read(&database, r#"match $n isa node, has name "new";"#);

    assert!(names.is_empty());
}

#[test]
fn too_many_of_an_attribute_is_cnt5_at_the_commit() {
    let database = graph();

    let (at_query, at_commit) = write_failure(
        &database,
        r#"match $n isa node, has name "b"; insert $n has nick "1", has nick "2", has nick "3";"#,
    );

    assert_eq!(at_query, None);
    let error = at_commit.unwrap();
    assert_eq!(error.code(), "CNT5");
    assert_eq!(error.chain(), ["DCT3", "COW5", "DVL10", "CNT5"]);
    assert!(error.to_string().contains("@card(0..2)"), "{error}");
}

#[test]
fn a_missing_key_is_cnt5_at_the_commit() {
    let database = graph();

    let (at_query, at_commit) = write_failure(&database, "insert $n isa node, has age 9;");

    assert_eq!(at_query, None);
    let error = at_commit.unwrap();
    assert_eq!(error.code(), "CNT5");
    assert_eq!(error.chain(), ["DCT3", "COW5", "DVL8", "CNT5"]);
    assert!(error.to_string().contains("@card(1..1)"), "{error}");
}

#[test]
fn a_value_that_does_not_match_its_regex_is_cnt6_at_the_query() {
    let database = database(CHECKED);

    let (at_query, _) = write_failure(&database, r#"insert $p isa player, has email "nope";"#);

    assert_eq!(at_query.unwrap().code(), "CNT6");
}

#[test]
fn a_value_out_of_its_range_is_cnt7_at_the_query() {
    let database = database(CHECKED);

    let (at_query, _) = write_failure(&database, "insert $p isa player, has score 101;");

    assert_eq!(at_query.unwrap().code(), "CNT7");
}

#[test]
fn a_value_not_among_its_values_is_cnt8_at_the_query() {
    let database = database(CHECKED);

    let (at_query, _) = write_failure(&database, r#"insert $p isa player, has colour "blue";"#);

    assert_eq!(at_query.unwrap().code(), "CNT8");
}

#[test]
fn values_within_their_constraints_are_taken() {
    let database = database(CHECKED);

    let failure = write_failure(
        &database,
        r#"insert $p isa player, has email "a@b", has score 100, has colour "red";"#,
    );

    assert_eq!(failure, (None, None));
}

#[test]
fn the_second_of_two_conflicting_writes_is_stc2_at_its_commit() {
    let database = graph();
    let mut first = database.begin(TransactionKind::Write).unwrap();
    let mut second = database.begin(TransactionKind::Write).unwrap();
    first
        .query(r#"insert $n isa node, has name "same";"#, &[])
        .unwrap();
    second
        .query(r#"insert $n isa node, has name "same";"#, &[])
        .unwrap();

    first.commit().unwrap();
    let error = second.commit().unwrap_err();

    assert_eq!(error.code(), "STC2");
    assert_eq!(
        support::read(&database, r#"match $n isa node, has name "same";"#).len(),
        1
    );
}

#[test]
fn a_function_recursing_through_a_negation_is_fun9_at_the_commit() {
    let database = graph();
    let mut schema = database.begin(TransactionKind::Schema).unwrap();
    schema
        .query(
            "define
              fun unreachable($x: node) -> { node }:
                match $y isa node; not { let $z in unreachable($y); $z is $x; };
                return { $y };",
            &[],
        )
        .unwrap();

    let error = schema.commit().unwrap_err();

    assert_eq!(error.code(), "FUN9");
    assert_eq!(error.chain(), ["SCT5", "FUN9"]);
}

#[test]
fn a_failed_schema_query_closes_the_transaction() {
    let database = graph();
    let mut schema = database.begin(TransactionKind::Schema).unwrap();

    let error = schema
        .query("define entity node, owns nope;", &[])
        .unwrap_err();

    assert!(matches!(error, MemoryError::Engine { .. }), "{error:?}");
    assert!(!schema.is_open());
    let closed = schema.query("match $n isa node;", &[]).unwrap_err();
    assert!(matches!(closed, MemoryError::Closed { .. }), "{closed:?}");
}

#[test]
fn a_query_that_does_not_parse_is_tql0_and_leaves_the_transaction_usable() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();

    let error = write.query("match $n isa ;", &[]).unwrap_err();

    assert_eq!(error.code(), "TQL0");
    assert_eq!(error.chain(), ["QEX1", "TQL0"]);
    assert!(write.is_open());
    write
        .query(r#"insert $n isa node, has name "after";"#, &[])
        .unwrap();
    write.commit().unwrap();
}

#[test]
fn a_failed_read_is_inf2_and_leaves_a_write_transaction_usable() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(r#"insert $n isa node, has name "before";"#, &[])
        .unwrap();

    let error = write.query("match $n isa nope;", &[]).unwrap_err();

    assert_eq!(error.code(), "INF2");
    assert_eq!(error.chain(), ["QEX8", "QUA1", "INF2"]);
    assert_eq!(
        rows(&mut write, r#"match $n isa node, has name "before";"#).len(),
        1
    );
    write.commit().unwrap();
}

#[test]
fn a_given_value_of_the_wrong_type_fails_the_read_and_leaves_the_transaction_usable() {
    let database = graph();
    let mut read = database.begin(TransactionKind::Read).unwrap();
    let query = "given $age: integer; match $n isa node, has age == $age;";

    let error = read.query(query, &[("age", text("two"))]).unwrap_err();

    assert_eq!(error.code(), "GVN7");
    assert_eq!(rows(&mut read, "match $n isa node;").len(), 4);
}

#[test]
fn an_error_carries_the_engines_trace_root_cause_first() {
    let database = graph();
    let mut read = database.begin(TransactionKind::Read).unwrap();

    let MemoryError::Engine {
        domain,
        trace,
        message,
        ..
    } = read.query("match $n isa nope;", &[]).unwrap_err()
    else {
        panic!("the engine refuses an unknown type");
    };

    assert_eq!(domain, "Type inference");
    assert_eq!(message, "[INF2] Type label 'nope' not found.");
    assert_eq!(trace.first(), Some(&message));
    assert_eq!(trace.len(), 3);
}
