//! A memory database answers as the pinned server does, with no server to ask.
//!
//! The scripts are the ones `the_engine_and_the_server_agree` replays on the container, where
//! every outcome must equal the server's. Here their outcomes in memory are held to what the
//! server was seen to answer, so a change of the adapter shows in the default run.

mod scripts;

use std::sync::Arc;

use fundamental_core::model::typeql::Value;
use fundamental_typeql::{Backend, BeginOptions, Query, TransactionKind, TypeqlError};
use fundamental_typeql_memory::MemoryTypedb;
use scripts::script::{play_script, scripts};
use tokio::task::JoinSet;

/// The outcomes of the script named `name`, without those of storing its two people.
async fn played(name: &str) -> Vec<String> {
    let (_, script) = scripts()
        .into_iter()
        .find(|(script, _)| *script == name)
        .unwrap_or_else(|| panic!("no script `{name}`"));
    let pool = MemoryTypedb::new().expect("a memory database").pool();
    let outcomes = play_script(&pool, &script).await;
    let stored = if script.len() > 7 && outcomes[6] == "ok ()" {
        7
    } else {
        0
    };
    outcomes[stored..].to_vec()
}

const ADA_AND_BOB: &str = "ok 2 answers\n\
    [(\"id\", Attribute { label: \"pid\", value: String(\"a\") }), (\"p\", Entity { label: \"person\", instance: \"0x#\" })]\n\
    [(\"id\", Attribute { label: \"pid\", value: String(\"b\") }), (\"p\", Entity { label: \"person\", instance: \"0x#\" })]";

const TAKEN_KEY: &str = "refused TYPEQL_001 [CNT9] unique or key violation [CNT9]: \
                         CNT9 < DVL9 < COW5 < WEX1 < PEX6 < QEX14";

#[tokio::test(flavor = "multi_thread")]
async fn a_query_of_the_wrong_kind_is_refused_with_the_servers_code_and_ends_nothing() {
    let schema =
        played("a schema query in a write transaction is refused and leaves it open").await;
    assert_eq!(
        schema,
        [
            "ok begun",
            "refused TYPEQL_010 [TSV8] TypeDB error [TSV8]: TSV8",
            "ok 0 answers\n",
            "ok ()"
        ]
    );

    let write = played("a write in a read transaction is refused and leaves it open").await;
    assert_eq!(
        write,
        [
            "ok begun",
            "refused TYPEQL_010 [TSV9] TypeDB error [TSV9]: TSV9",
            ADA_AND_BOB,
            "refused TYPEQL_010 [TSV2] TypeDB error [TSV2]: TSV2"
        ]
    );

    let rollback = played("a read transaction is rolled back").await;
    assert_eq!(
        rollback[2], "refused TYPEQL_010 [TSV3] TypeDB error [TSV3]: TSV3",
        "a server refuses to roll a read transaction back; a pool's own reads only log it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_does_not_parse_and_a_read_that_fails_leave_the_transaction_open() {
    let parse = played("a query that does not parse leaves the transaction open").await;
    assert_eq!(
        parse[1],
        "refused TYPEQL_010 [TQL0] TypeDB error [TQL0]: TQL0 < TQL03 < QEX1 < TSV11"
    );
    assert_eq!(
        &parse[2..4],
        [
            "ok 1 answers\n[(\"p\", Entity { label: \"person\", instance: \"0x#\" })]",
            "ok ()"
        ]
    );
    assert!(parse[5].starts_with("ok 3 answers"), "{}", parse[5]);

    let read = played("a read that fails leaves the transaction open").await;
    let unknown = "refused TYPEQL_010 [INF2] TypeDB error [INF2]: INF2 < QUA1 < QEX8";
    assert_eq!(
        read,
        [
            "ok begun",
            unknown,
            ADA_AND_BOB,
            "ok begun",
            unknown,
            ADA_AND_BOB,
            "ok ()"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_write_ends_the_transaction_and_every_step_after_repeats_the_refusal() {
    let refused =
        played("a refused write ends the transaction, and every step after says why").await;
    assert_eq!(
        refused,
        ["ok begun", TAKEN_KEY, TAKEN_KEY, TAKEN_KEY, TAKEN_KEY]
    );

    let rolled_back = played("a refused write ends the transaction before a rollback").await;
    assert_eq!(
        rolled_back,
        ["ok begun", TAKEN_KEY, "ok ()", "ok begun", ADA_AND_BOB]
    );

    let unknown = played("a write naming no type ends the transaction").await;
    let no_type = "refused TYPEQL_010 [INF2] TypeDB error [INF2]: INF2 < QUA1 < QEX8";
    assert_eq!(unknown, ["ok begun", no_type, no_type, "ok ()"]);

    let range = played("a value out of its range is refused by its statement").await;
    let out_of_range = "refused TYPEQL_003 [CNT7] value constraint violation [CNT7]: \
                        CNT7 < DVL7 < COW5 < WEX1 < PEX6 < QEX14";
    assert_eq!(range, ["ok begun", out_of_range, out_of_range]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_schema_query_that_fails_ends_the_transaction_and_defines_nothing() {
    let failed = played("a schema query that fails ends the transaction").await;
    let no_attribute = "refused TYPEQL_010 [SYR8] TypeDB error [SYR8]: SYR8 < DEX3 < QEX2 < TSV10";

    assert_eq!(
        failed,
        [
            "ok begun",
            no_attribute,
            no_attribute,
            no_attribute,
            "ok \"define\""
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_checked_at_commit_is_refused_by_the_commit_and_nothing_is_kept() {
    let keyless = played("an entity with no key is refused at commit").await;

    assert!(keyless[1].starts_with("ok 1 answers"), "{}", keyless[1]);
    assert_eq!(
        keyless[2], ADA_AND_BOB,
        "the entity has no key to be read by"
    );
    assert_eq!(
        keyless[3],
        "refused TYPEQL_002 [CNT5] cardinality violation [CNT5]: \
         CNT5 < DVL8|DVL10 < COW5 < DCT3 < SRV19 < TSV5"
    );
    assert_eq!(&keyless[4..], ["ok begun", ADA_AND_BOB]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_schema_is_the_text_a_server_gives() {
    let empty = played("an empty database has an empty schema").await;
    assert_eq!(empty[0], "ok \"define\"");

    let defined = played("the schema is read as text").await;
    assert_eq!(
        defined,
        [
            "ok \"define\\n\\nattribute pid,\\n value string;\\nattribute name,\\n value string;\\n\
          attribute age,\\n value integer @range(0..150);\\nattribute price,\\n value decimal;\\n\
          entity person,\\n  owns age,\\n  owns name @card(0..),\\n  owns pid @key,\\n  \
          plays friendship:friend;\\nentity item,\\n  owns pid @key,\\n  owns price;\\n\
          relation friendship,\\n  relates friend @card(0..);\\n\
          fun adults() -> { person }: match $p isa person, has age >= 18; return { $p };\""
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_stage_answers_a_row_for_each_match_and_none_for_no_match() {
    let wrote = played("a write stage that matched nothing answers no row").await;
    let person = "ok 1 answers\n[(\"p\", Entity { label: \"person\", instance: \"0x#\" })]";

    assert_eq!(&wrote[1..3], ["ok 0 answers\n", "ok 0 answers\n"]);
    assert_eq!(wrote[3], person, "an insert");
    assert!(
        wrote[4].starts_with("ok 1 answers\n[(\"n\", Attribute"),
        "a delete: {}",
        wrote[4]
    );
    assert_eq!(wrote[5], person, "an update");
    assert_eq!(wrote[6], person, "a put");
    assert!(wrote[7].starts_with("ok 2 answers"), "{}", wrote[7]);
    assert_eq!(wrote[8], "ok ()");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_holds_instances_attributes_values_types_roles_and_nothing() {
    let rows = played("rows hold instances, attributes, values, types, roles and nothing").await;

    assert!(
        rows[1].contains("(\"f\", Relation { label: \"friendship\", instance: \"0x#\" })"),
        "{}",
        rows[1]
    );
    assert_eq!(
        rows[2],
        "ok 1 answers\n[(\"t\", Type { label: \"person\" })]"
    );
    let role = "ok 1 answers\n[(\"role\", Type { label: \"friendship:friend\" })]";
    assert_eq!(
        &rows[3..5],
        [role, role],
        "a role type is named with its relation"
    );
    assert!(
        rows[6].contains("(\"age\", None)"),
        "an unbound optional: {}",
        rows[6]
    );
    assert_eq!(
        rows[7],
        "ok 1 answers\n[(\"n\", Value(Integer(1))), (\"oldest\", Value(Integer(36)))]"
    );
    assert_eq!(
        rows[8], "ok 1 answers\n[(\"n\", Value(Integer(0))), (\"oldest\", None)]",
        "a reduction of nothing"
    );
    assert_eq!(rows[9], "ok 1 answers\n[(\"next\", Value(Integer(37)))]");
    assert!(
        rows[10].starts_with("ok 1 answers\n[(\"n\", Attribute { label: \"name\""),
        "a function: {}",
        rows[10]
    );
    assert!(rows[11].starts_with("ok 4 answers"), "{}", rows[11]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_answers_documents_and_a_decimal_is_read_only_in_one() {
    let fetched = played("a fetch answers documents").await;
    assert_eq!(
        fetched[1],
        "ok 2 answers\n\
         {\"age\":36,\"all\":{\"age\":36,\"name\":[\"Ada\"],\"pid\":\"a\"},\"id\":\"a\",\"names\":[\"Ada\"]}\n\
         {\"age\":null,\"all\":{\"name\":[\"Bob\"],\"pid\":\"b\"},\"id\":\"b\",\"names\":[\"Bob\"]}"
    );

    let decimal = played("a decimal is stored and cannot be read into a row").await;
    assert!(
        decimal[2].starts_with("refused TYPEQL_011 [-] a `decimal` value cannot be read"),
        "{}",
        decimal[2]
    );
    assert_eq!(decimal[3], "ok 1 answers\n{\"price\":\"9.99dec\"}");
    assert_eq!(
        decimal[4], "ok ()",
        "a value that cannot be read ends nothing"
    );
}

/// TypeDB 3.15.0's planner asserts that a comparison has a variable in it. A server does not
/// survive the panic; here it is one failed query.
///
/// `typeql!` refuses such a comparison because of this, and a transaction refuses to send one,
/// so the query is handed to the backend, under the pool. When a TypeDB upgrade makes this
/// test fail, the engine answers it, and those refusals and their tests can go.
#[tokio::test(flavor = "multi_thread")]
async fn a_comparison_of_two_constants_is_one_failed_query_and_not_a_crash() {
    let database = MemoryTypedb::new().expect("a memory database");
    let pool = database.pool();
    let mut tx = database
        .backend()
        .begin(TransactionKind::Read, &BeginOptions::new())
        .await
        .expect("begun");

    let refused = tx.query(&Query::new("match 1 == 0;")).await;

    assert!(
        matches!(
            &refused,
            Err(TypeqlError::Server { code, detail })
                if code.is_empty() && detail.contains("the in-process TypeDB engine panicked")
        ),
        "{refused:?}"
    );
    drop(tx);
    let after = pool.begin(TransactionKind::Read).await.expect("begun");
    let answer = after.query(&Query::new("match entity $t;")).await;
    assert_eq!(answer.expect("the database still answers").into_rows(), []);
}

/// Whether the engine panics on `query`, asked in a transaction of its own that is begun on
/// the backend: a pool's transaction refuses to send what these tests ask.
async fn panics(database: &MemoryTypedb, query: Query) -> bool {
    let mut tx = database
        .backend()
        .begin(TransactionKind::Read, &BeginOptions::new())
        .await
        .expect("begun");
    match tx.query(&query).await {
        Err(TypeqlError::Server { detail, .. }) => detail.contains("num_input_variables > 0"),
        Ok(_) => false,
        Err(other) => panic!("{}: {other:?}", query.body()),
    }
}

/// The shapes `typeql!` and a transaction refuse are the ones the engine panics on: two bare
/// literals, with any comparator, in any pattern. When an upgrade answers one of them, this
/// fails, and the refusal can be narrowed or dropped.
#[tokio::test(flavor = "multi_thread")]
async fn two_literals_compared_panic_the_engine_wherever_they_stand() {
    let database = MemoryTypedb::new().expect("a memory database");

    for text in [
        "match 1 == 1;",
        "match 1 != 0;",
        "match 1 < 2;",
        "match 1 >= 2;",
        "match \"a\" like \"a\";",
        "match \"ab\" contains \"a\";",
        "match true == true;",
        "match -1 == -1;",
        "match let $x = 1; 1 == 1;",
        "match let $x = 1; { 1 == 1; };",
        "match not { 1 == 0; };",
        "match { 1 == 1; } or { 1 == 0; };",
        "match try { 1 == 1; };",
        "match let $x = 1; match 1 == 1;",
        "match let $x = 1; fetch { \"x\": [ match 1 == 1; fetch { \"n\": $x }; ] };",
        "with fun f() -> integer: match 1 == 1; let $x = 1; return first $x; \
         match let $y = f();",
    ] {
        assert!(panics(&database, Query::new(text)).await, "{text}");
    }
}

/// What `typeql!` and a transaction let through is answered: a variable on a side, a value
/// bound by `given` included, as `typeql!` lowers `{a} == {b}`, or an expression on a side.
#[tokio::test(flavor = "multi_thread")]
async fn a_comparison_with_a_variable_or_an_expression_on_a_side_is_answered() {
    let database = MemoryTypedb::new().expect("a memory database");

    for text in [
        "match let $x = 1; $x == 0;",
        "match let $x = 1; 1 == $x;",
        "match (1) == 1;",
        "match 1 == 1 + 1;",
        "match abs(1) == 1;",
        "match not { 1 + 0 == 0; };",
        "with fun f($a: integer, $b: integer) -> integer: match $a == $b; return first $a; \
         match let $y = f(1, 1);",
    ] {
        assert!(!panics(&database, Query::new(text)).await, "{text}");
    }
    for text in [
        "match $a == $b;",
        "match $a == 1;",
        "match not { $a == $b; };",
        "match { $a == $b; } or { $a == 2; };",
        "match try { $a == $b; };",
    ] {
        let query = Query::new(text)
            .bind("a", Value::Integer(1))
            .bind("b", Value::Integer(1));
        assert!(!panics(&database, query).await, "{text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_databases_share_nothing_and_two_pools_of_one_share_everything() {
    let database = MemoryTypedb::new().expect("a memory database");
    let (one, two) = (database.pool(), database.pool());
    let other = MemoryTypedb::new().expect("a memory database").pool();
    let schema = one.begin(TransactionKind::Schema).await.expect("begun");
    schema
        .query(&Query::new("define entity person;"))
        .await
        .expect("defined");
    schema.commit().await.expect("committed");

    assert!(two.schema().await.expect("read").contains("entity person"));
    assert_eq!(other.schema().await.expect("read"), "define");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_connection_begins_nothing_more_and_leaves_the_others_open() {
    let database = MemoryTypedb::new().expect("a memory database");
    let (closed, open) = (database.pool(), database.pool());

    closed.close().await;

    let refused = closed.begin(TransactionKind::Read).await;
    assert!(
        matches!(&refused, Err(TypeqlError::Connection { detail }) if detail.contains("[CXN05]")),
        "{refused:?}"
    );
    assert!(closed.ping().await.is_err());
    assert!(closed.schema().await.is_err());
    open.ping().await.expect("another connection is its own");
    open.begin(TransactionKind::Read).await.expect("begun");
}

/// The engine blocks while it works: none of it may run on the one thread of this runtime.
#[tokio::test(flavor = "current_thread")]
async fn many_transactions_at_once_never_block_a_single_threaded_runtime() {
    let pool = Arc::new(MemoryTypedb::new().expect("a memory database").pool());
    let schema = pool.begin(TransactionKind::Schema).await.expect("begun");
    let define = "define attribute pid, value string; entity person, owns pid @key;";
    schema.query(&Query::new(define)).await.expect("defined");
    schema.commit().await.expect("committed");

    let mut writers = JoinSet::new();
    for writer in 0..24 {
        let pool = Arc::clone(&pool);
        writers.spawn(async move {
            let tx = pool.begin(TransactionKind::Write).await?;
            let insert = Query::new("insert $p isa person, has pid == $pid;")
                .bind("pid", Value::String(format!("p{writer}")));
            tx.query(&insert).await?;
            tx.commit().await
        });
    }
    while let Some(written) = writers.join_next().await {
        written.expect("joined").expect("written");
    }

    let read = pool.begin(TransactionKind::Read).await.expect("begun");
    let count = Query::new("match $p isa person; reduce $n = count;");
    let rows = read.query(&count).await.expect("counted").into_rows();
    assert_eq!(
        format!("{:?}", rows[0].columns()),
        "[(\"n\", Value(Integer(24)))]"
    );
}
