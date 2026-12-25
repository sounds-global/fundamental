//! Fixed scripts below the repositories: the rules a server's transaction service adds
//! around the engine, and the shapes of an answer.
//!
//! No script sends a bare comparison of constants: the pinned server does not survive one.

use fundamental_typeql::{Query, TransactionKind, TypeqlPool, TypeqlTransaction};

use super::shown::{answered, refusal, shown};

/// One step of a script, on the one transaction it holds open.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    Begin(TransactionKind),
    Query(&'static str),
    Commit,
    Rollback,
    /// The schema's text, as the pool reads it.
    Schema,
}

use Step::{Begin, Commit, Rollback, Schema};
use TransactionKind::{Read, Write};

const DEFINE: Step = Step::Query(
    "define attribute pid, value string; attribute name, value string; \
     attribute age, value integer @range(0..150); attribute price, value decimal; \
     entity person, owns pid @key, owns name @card(0..), owns age, plays friendship:friend; \
     entity item, owns pid @key, owns price; \
     relation friendship, relates friend @card(0..); \
     fun adults() -> { person }: match $p isa person, has age >= 18; return { $p };",
);

const ADA: Step = Step::Query(r#"insert $p isa person, has pid "a", has name "Ada", has age 36;"#);
const BOB: Step = Step::Query(r#"insert $p isa person, has pid "b", has name "Bob";"#);
const EVERYONE: Step = Step::Query("match $p isa person, has pid $id; sort $id;");

/// A database with the schema and two people.
const STORED: [Step; 7] = [
    Begin(TransactionKind::Schema),
    DEFINE,
    Commit,
    Begin(Write),
    ADA,
    BOB,
    Commit,
];

fn after_stored(steps: &[Step]) -> Vec<Step> {
    STORED.iter().chain(steps).copied().collect()
}

/// Every script, under what it shows.
pub fn scripts() -> Vec<(&'static str, Vec<Step>)> {
    [
        kind_scripts(),
        refusal_scripts(),
        commit_scripts(),
        row_scripts(),
        document_scripts(),
    ]
    .concat()
}

fn kind_scripts() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        (
            "a schema query in a write transaction is refused and leaves it open",
            vec![
                Begin(Write),
                DEFINE,
                Step::Query("match entity $t;"),
                Commit,
            ],
        ),
        (
            "a write in a read transaction is refused and leaves it open",
            after_stored(&[Begin(Read), ADA, EVERYONE, Commit]),
        ),
        (
            "a read transaction is rolled back",
            after_stored(&[Begin(Read), EVERYONE, Rollback]),
        ),
        (
            "a query that does not parse leaves the transaction open",
            after_stored(&[
                Begin(Write),
                Step::Query("match $p isa;; person"),
                Step::Query(r#"insert $p isa person, has pid "c";"#),
                Commit,
                Begin(Read),
                EVERYONE,
            ]),
        ),
    ]
}

fn refusal_scripts() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        (
            "a refused write ends the transaction, and every step after says why",
            after_stored(&[Begin(Write), ADA, EVERYONE, BOB, Commit]),
        ),
        (
            "a refused write ends the transaction before a rollback",
            after_stored(&[Begin(Write), ADA, Rollback, Begin(Read), EVERYONE]),
        ),
        (
            "a write naming no type ends the transaction",
            after_stored(&[
                Begin(Write),
                Step::Query("insert $g isa ghost;"),
                EVERYONE,
                Rollback,
            ]),
        ),
        (
            "a read that fails leaves the transaction open",
            after_stored(&[
                Begin(Read),
                Step::Query("match $g isa ghost;"),
                EVERYONE,
                Begin(Write),
                Step::Query("match $g isa ghost;"),
                EVERYONE,
                Commit,
            ]),
        ),
    ]
}

fn commit_scripts() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        (
            "a schema query that fails ends the transaction",
            vec![
                Begin(TransactionKind::Schema),
                Step::Query("define entity person, owns ghost;"),
                Step::Query("define entity person;"),
                Commit,
                Schema,
            ],
        ),
        (
            "a value out of its range is refused by its statement",
            after_stored(&[
                Begin(Write),
                Step::Query(r#"insert $p isa person, has pid "c", has age 200;"#),
                Commit,
            ]),
        ),
        (
            "an entity with no key is refused at commit",
            after_stored(&[
                Begin(Write),
                Step::Query("insert $p isa person;"),
                EVERYONE,
                Commit,
                Begin(Read),
                EVERYONE,
            ]),
        ),
        (
            "a schema change the data breaks is refused",
            after_stored(&[
                Begin(TransactionKind::Schema),
                Step::Query("redefine entity person owns name @card(1..);"),
                Commit,
                Schema,
            ]),
        ),
        (
            "a write that changes nothing is committed",
            after_stored(&[Begin(Write), EVERYONE, Commit, Begin(Write), Rollback]),
        ),
    ]
}

fn row_scripts() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        ("the schema is read as text", after_stored(&[Schema])),
        (
            "an empty database has an empty schema",
            vec![Schema, Begin(Read), Step::Query("match entity $t;")],
        ),
        (
            "a write stage that matched nothing answers no row",
            after_stored(&[
                Begin(Write),
                Step::Query(r#"match $p isa person, has pid "none"; insert $p has name "x";"#),
                Step::Query(r#"match $p isa person, has pid "none"; delete $p;"#),
                Step::Query(r#"match $p isa person, has pid "a"; insert $p has name "Countess";"#),
                Step::Query(
                    r#"match $p isa person, has pid "b", has name $n; delete has $n of $p;"#,
                ),
                Step::Query(r#"match $p isa person, has pid "b"; update $p has age 41;"#),
                Step::Query(r#"put $p isa person, has pid "c";"#),
                Step::Query("match $p isa person, has name $a; sort $a;"),
                Commit,
            ]),
        ),
        (
            "rows hold instances, attributes, values, types, roles and nothing",
            after_stored(&[
                Begin(Write),
                Step::Query(
                    r#"match $a isa person, has pid "a"; $b isa person, has pid "b";
                       insert $f isa friendship, links (friend: $a, friend: $b);"#,
                ),
                Step::Query("match $t sub person;"),
                Step::Query("match friendship relates $role;"),
                Step::Query("match person plays $role;"),
                Step::Query(
                    "match $f isa friendship, links ($role: $p); $p has pid $id; sort $id;",
                ),
                Step::Query("match $p isa $t, has pid $id; try { $p has age $age; }; sort $id;"),
                Step::Query(
                    "match $p isa person, has age $a; reduce $n = count, $oldest = max($a);",
                ),
                Step::Query(
                    "match $p isa person, has age $a; $a > 99; reduce $n = count, $oldest = max($a);",
                ),
                Step::Query("match $p isa person, has age $a; let $next = $a + 1; select $next;"),
                Step::Query("match let $p in adults(); $p has name $n;"),
                Step::Query("match attribute $t;"),
                Commit,
            ]),
        ),
    ]
}

fn document_scripts() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        (
            "a fetch answers documents",
            after_stored(&[
                Begin(Read),
                Step::Query(
                    r#"match $p isa person, has pid $id; sort $id;
                       fetch { "id": $id, "names": [ $p.name ], "age": $p.age, "all": { $p.* } };"#,
                ),
            ]),
        ),
        (
            "a decimal is stored and cannot be read into a row",
            after_stored(&[
                Begin(Write),
                Step::Query(r#"insert $i isa item, has pid "i", has price 9.99dec;"#),
                Step::Query("match $i isa item, has price $p;"),
                Step::Query(r#"match $i isa item; fetch { "price": $i.price };"#),
                Commit,
            ]),
        ),
    ]
}

/// Runs `script` on `pool`'s empty database, and answers the outcome of each step.
pub async fn play_script(pool: &TypeqlPool, script: &[Step]) -> Vec<String> {
    let mut open: Option<TypeqlTransaction> = None;
    let mut outcomes = Vec::with_capacity(script.len());
    for step in script {
        let outcome = match (step, open.take()) {
            (Begin(kind), _) => match pool.begin(*kind).await {
                Ok(tx) => {
                    open = Some(tx);
                    "ok begun".to_owned()
                }
                Err(error) => refusal(&error),
            },
            (Step::Query(text), Some(tx)) => {
                let answer = tx.query(&Query::new(*text)).await;
                open = Some(tx);
                answered(answer, text.contains("sort "))
            }
            (Commit, Some(tx)) => shown(&tx.commit().await),
            (Rollback, Some(tx)) => shown(&tx.rollback().await),
            (Schema, tx) => {
                open = tx;
                shown(&pool.schema().await)
            }
            (Step::Query(_) | Commit | Rollback, None) => "no transaction".to_owned(),
        };
        outcomes.push(outcome);
    }
    outcomes
}
