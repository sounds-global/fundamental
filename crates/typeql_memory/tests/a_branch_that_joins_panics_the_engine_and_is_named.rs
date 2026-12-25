//! TypeDB 3.15.0 panics on a `try` block or a branch of an `or` that joins, under the plans it
//! picks once it has counted what is stored (typedb issue 8128). A server exits on that panic;
//! here it is one failed query, told as the defect it is.
//!
//! These queries are asked of the engine in this process only: never send one to a server.
//! When an upgrade of TypeDB makes the first test fail, the engine answers the shape, and the
//! guide's section on it, the message of the panic and this file can go.

use fundamental_typeql::{Backend, BeginOptions, Query, TransactionKind, TypeqlError};
use fundamental_typeql_memory::MemoryTypedb;

/// How many times each query is planned anew, over a database that has grown since.
const PLANS: usize = 24;

const SCHEMA: &str = "define attribute name value string; attribute email value string; \
    attribute since value integer; \
    relation employment relates employee @card(0..), relates employer, owns since; \
    entity person owns name, owns email @card(0..), plays employment:employee; \
    entity company owns name, plays employment:employer;";

/// Runs `text` in a transaction of `kind` of its own, and commits it.
async fn run(database: &MemoryTypedb, kind: TransactionKind, text: &str) {
    let options = BeginOptions::new();
    let begun = database.backend().begin(kind, &options).await;
    let mut tx = begun.expect("begun");
    tx.query(&Query::new(text)).await.expect(text);
    tx.commit().await.expect("committed");
}

/// What the engine says when it panics on `text`, read in a transaction of its own.
async fn panic_of(database: &MemoryTypedb, text: &str) -> Option<String> {
    let options = BeginOptions::new();
    let backend = database.backend();
    let begun = backend.begin(TransactionKind::Read, &options).await;
    let mut tx = begun.expect("begun");
    match tx.query(&Query::new(text)).await {
        Ok(_) => None,
        Err(TypeqlError::Server { code, detail }) if code.is_empty() => Some(detail),
        Err(other) => panic!("{text}: {other:?}"),
    }
}

/// What the engine said each time it panicked on one of `queries`, with the query's index.
///
/// Each round stores a person with a name and two emails, employed with the person before
/// them at the one company, and commits the schema again: TypeDB counts what is stored at a
/// schema commit, and plans every query anew after it.
async fn panics(queries: &[&str]) -> Vec<(usize, String)> {
    let database = MemoryTypedb::new().expect("a memory database");
    run(&database, TransactionKind::Schema, SCHEMA).await;
    let first = "insert $c isa company, has name 'c0'; \
                 $p isa person, has name 'p0', has email 'p0@example.com';";
    run(&database, TransactionKind::Write, first).await;

    let mut said = Vec::new();
    for round in 1..=PLANS {
        let before = round - 1;
        let insert = format!(
            "match $c isa company; $o isa person, has name 'p{before}'; \
             insert $p isa person, has name 'p{round}', has email 'p{round}@example.com', \
             has email 'q{round}@example.com'; \
             $e isa employment, links (employee: $p, employee: $o, employer: $c), \
             has since {round};"
        );
        run(&database, TransactionKind::Write, &insert).await;
        run(&database, TransactionKind::Schema, SCHEMA).await;
        for (index, query) in queries.iter().enumerate() {
            said.extend(panic_of(&database, query).await.map(|panic| (index, panic)));
        }
    }
    said
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_that_joins_is_one_failed_query_that_names_the_defect() {
    // The first is the query of the issue. The others panic under fewer plans, and not in
    // every run.
    let joined = [
        "match try { $t links (employee: $s); $s has $y; };",
        "match $t isa employment; { $t links (employee: $s); $s has $y; } or \
         { $t links (employer: $s); $s has $y; };",
        // Naming the attribute type does not help,
        "match $t isa employment; { $t links (employee: $s); $s has name $y; } or \
         { $t links (employer: $s); $s has name $y; };",
        // nor does a stage of its own for the branches.
        "match $t isa employment; match { $t links (employee: $s); $s has $y; } or \
         { $t links (employer: $s); $s has $y; };",
    ];

    let said = panics(&joined).await;

    let reported = said.iter().filter(|(query, _)| *query == 0).count();
    assert!(reported > 0, "the engine answered `{}`", joined[0]);
    for (_, panic) in &said {
        assert!(
            panic.starts_with("the in-process TypeDB engine panicked: "),
            "{panic}"
        );
        assert!(
            panic.contains("out of range for slice of length"),
            "{panic}"
        );
        assert!(
            panic.contains("https://github.com/typedb/typedb/issues/8128"),
            "{panic}"
        );
        assert!(panic.contains("A TypeDB server exits on it"), "{panic}");
    }
}

/// What the guide tells to write instead: the join outside the block, one statement in each
/// branch, or branches that only check what is bound.
#[tokio::test(flavor = "multi_thread")]
async fn a_join_outside_the_branches_is_answered_under_every_plan() {
    let written_instead = [
        "match $t links (employee: $s); try { $s has $y; };",
        "match $t isa employment; $t links (employee: $s); try { $s has $y; };",
        "match $t links (employee: $s); $s has $y;",
        "match $t links (employee: $s); { $s has name $y; } or { $s has email $y; };",
        "match $t isa employment; try { $t links (employee: $s); };",
        "match $t isa employment; { $t links (employee: $s); } or { $t links (employer: $s); };",
        "match $s isa person; try { $s has $y; };",
        "match $t isa employment; $t links ($role: $s); $s has $k; \
         { $role label employment:employee; $k isa name; } or \
         { $role label employment:employer; $k isa name; }; select $t, $role, $k;",
    ];

    assert_eq!(panics(&written_instead).await, []);
}

/// The shapes this framework lowers to, written out: the selected instance comes from a
/// stage before the branches, and a branch reads a player's key, of which there is one.
#[tokio::test(flavor = "multi_thread")]
async fn the_shapes_the_framework_lowers_to_are_answered_under_every_plan() {
    let lowered = [
        // What a typed query and a raw read hydrate with,
        "match $e isa employment; match { $e has $a; let $part = 0; } or \
         { $e links (employee: $p1); $p1 has name $a; let $part = 1; } or \
         { $e links (employer: $p2); $p2 has name $a; let $part = 2; }; \
         let $i0 = iid($e); select $i0, $part, $a;",
        // after a `distinct` too.
        "match $e isa employment; $e links (employee: $x); select $e; distinct; \
         match { $e has $a; let $part = 0; } or \
         { $e links (employee: $p1); $p1 has name $a; let $part = 1; } or \
         { $e links (employer: $p2); $p2 has name $a; let $part = 2; }; \
         let $i0 = iid($e); select $i0, $part, $a;",
        // The players of a relation, by role.
        "match $r isa! employment; match $r links ($role: $p); $p has $k; \
         { $role label employment:employee; $k isa name; } or \
         { $role label employment:employer; $k isa name; }; select $r, $role, $k;",
        // A typed query's conditions: an `or` over a relation, through it, and a sort key.
        "match $e isa person; { $e has name == \"zzz\"; } or \
         { $t0 isa employment, links (employee: $e); $t0 has since >= 0; };",
        "match $e isa company; { $e has name == \"zzz\"; } or \
         { $t0 isa employment, links (employer: $e); $t0 links (employee: $t1); \
         $t1 has email $f; $f like \"p.*\"; };",
        "match $e isa person; not { $t0 isa employment, links (employee: $e); \
         $t0 links (employer: $t1); $t1 has name == \"zzz\"; };",
        "match $e isa person; $e has name $s0; try { $e has email $s1; };",
        // What is not deleted, softly.
        "match $r isa employment; not { $r has since 99; }; \
         not { $r links ($d_r); $d_r has email \"zzz\"; };",
        // A relation of exactly these players, and no other of them.
        "match $p0 isa person, has name \"p1\"; $p1 isa company; \
         $r isa! employment, links (employee: $p0, employer: $p1); \
         not { $r links (employee: $x0); not { $x0 is $p0; }; }; \
         not { $r links (employer: $x1); not { $x1 is $p1; }; };",
        "match $p0 isa person, has name \"p1\"; $p1 isa company; \
         not { $o isa! employment, links (employee: $p0, employer: $p1); \
         not { $o links (employee: $x0); not { $x0 is $p0; }; }; };",
        // What an entity owns but its key.
        "match $e isa person; $e has $a; not { $a isa name; };",
        // The instances still to seal.
        "match $e isa! person; { $e has name $a0; not { $a0 like \"x.*\"; }; } or \
         { $e has email $a1; not { $a1 like \"x.*\"; }; }; select $e; distinct; \
         reduce $c = count;",
    ];

    assert_eq!(panics(&lowered).await, []);
}
