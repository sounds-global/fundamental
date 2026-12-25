//! TypeDB 3.15.0 does not survive a query that compares two literals, so no pool and no
//! transaction sends one, whatever built it: it is refused first, and nothing is ended.
//!
//! These run on the engine in this process and not on the shared container: were the refusal
//! ever lost, the query would be one failed query here, and the end of the server there. The
//! engine is known to have seen nothing because it panics on these queries, and says so in
//! the error it answers; `crates/typeql_memory/tests` pins that it still does.

use fundamental_core::Error as _;
use fundamental_core::model::typeql::Value;
use fundamental_typeql::migration::{MigrationFile, TypeqlMigrationError, TypeqlMigrator};
use fundamental_typeql::{
    Answer, Query, QueryPart, TransactionKind, TypedQuery, TypeqlError, TypeqlPool, TypeqlResult,
    typeql,
};
use fundamental_typeql_memory::MemoryTypedb;

const FUNCTION: &str = "fun broken() -> integer: match 1 == 1; let $x = 1; return first $x;";

/// A pool on a database that declares a person with a name.
async fn people() -> TypeqlPool {
    let pool = MemoryTypedb::new().expect("a memory database").pool();
    let schema = pool.begin(TransactionKind::Schema).await.expect("begun");
    schema
        .query(&Query::new(
            "define attribute name value string; entity person owns name;",
        ))
        .await
        .expect("defined");
    schema.commit().await.expect("committed");
    pool
}

/// Asserts `answer` is the refusal of the comparison `compared`, made before the engine saw
/// the query.
fn assert_never_sent(answer: TypeqlResult<Answer>, compared: &str) {
    let refused = answer.expect_err("refused");
    assert_eq!(refused.error_code(), "TYPEQL_021", "{refused:?}");
    let TypeqlError::InvalidQuery { reason } = &refused else {
        panic!("{refused:?}");
    };
    let opening = format!("`{compared}` compares two constants, and that crashes TypeDB 3.15.0");
    assert!(reason.starts_with(&opening), "{reason}");
    assert!(reason.contains("Bind one side to a variable"), "{reason}");
    assert!(!reason.contains("panicked"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_is_refused_and_its_transaction_reads_on() {
    let pool = people().await;
    let tx = pool.begin(TransactionKind::Read).await.expect("begun");

    assert_never_sent(tx.query(&Query::new("match 1 == 0;")).await, "1 == 0");
    let nested = Query::new("match $p isa person; not { \"a\" like \"a\"; };");
    assert_never_sent(tx.query(&nested).await, "\"a\" like \"a\"");

    let answered = tx.query(&Query::new("match let $x = 1; $x == 1;")).await;
    assert_eq!(
        answered.expect("the transaction is open").into_rows().len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_is_refused_and_its_transaction_commits_what_it_wrote() {
    let pool = people().await;
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    tx.query(&Query::new("insert $p isa person, has name \"Ada\";"))
        .await
        .expect("inserted");

    let write = Query::new("match $p isa person; 1 == 1; insert $p has name $n;")
        .bind("n", Value::String("Eve".to_owned()));
    assert_never_sent(tx.query(&write).await, "1 == 1");

    tx.commit().await.expect("the transaction is open");
    let names = pool
        .query(&Query::new("match $p isa person, has name $n;"))
        .await
        .expect("read");
    assert_eq!(names.into_rows().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pool_refuses_it_in_the_transaction_it_opens_for_the_query() {
    let pool = people().await;

    assert_never_sent(pool.query(&Query::new("match 1 == 0;")).await, "1 == 0");
    let write = Query::new("match 1 == 0; insert $p isa person;");
    assert_never_sent(pool.query(&write).await, "1 == 0");
    let by_hand: TypedQuery = TypedQuery::from_parts(&[
        QueryPart::Text("match $p isa "),
        QueryPart::Label("person"),
        QueryPart::Text("; try { 1 < 2; };"),
    ]);
    assert_never_sent(pool.query(&by_hand).await, "1 < 2");

    let people = pool.query(&Query::new("match $p isa person;")).await;
    assert!(people.expect("the pool answers").into_rows().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schema_query_is_read_for_the_functions_it_declares() {
    let pool = people().await;
    let tx = pool.begin(TransactionKind::Schema).await.expect("begun");

    let declared = Query::new(format!("define {FUNCTION}"));
    assert_never_sent(tx.query(&declared).await, "1 == 1");

    tx.query(&Query::new("define entity company;"))
        .await
        .expect("the transaction is open");
    tx.commit().await.expect("committed");
    let schema = pool.schema().await.expect("read");
    assert!(schema.contains("entity company"), "{schema}");
    assert!(!schema.contains("broken"), "{schema}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_migration_file_that_holds_one_fails_on_its_statement_and_applies_nothing() {
    let pool = people().await;
    let before = pool.schema().await.expect("read");
    let text = format!("define entity company;\ndefine {FUNCTION}\n");
    let file = MigrationFile::new("0001_broken", text).expect("TypeQL the grammar parses");

    let failed = TypeqlMigrator::new(pool.clone())
        .apply_all(&[file])
        .await
        .expect_err("refused");

    let TypeqlMigrationError::MigrationFailed { step, cause, .. } = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(step, 2);
    assert_never_sent(Err(*cause), "1 == 1");
    assert_eq!(pool.schema().await.expect("read"), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_macro_lets_through_is_sent_and_answered() {
    let pool = people().await;
    let (one, other) = (1_i64, 1_i64);

    let equal = typeql! { match {one} == {other}; };
    assert_eq!(
        equal.to_typeql().matches("$bound_").count(),
        4,
        "{}",
        equal.to_typeql()
    );
    assert_eq!(
        pool.query(&equal)
            .await
            .expect("answered")
            .into_rows()
            .len(),
        1
    );

    let by_hand = Query::new("match $a == $b; (1) == 1;")
        .bind("a", Value::Integer(1))
        .bind("b", Value::Integer(2));
    assert!(
        pool.query(&by_hand)
            .await
            .expect("answered")
            .into_rows()
            .is_empty()
    );
}
