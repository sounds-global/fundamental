//! A typed query lowers to one TypeQL query the real grammar parses, with every value bound,
//! and reads its answers back from the rows a backend returns.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use fundamental_core::model::typeql::Value;
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::{
    Answer, Backend, BackendTransaction, Concept, Query, Row, TransactionKind, TypeqlError,
    TypeqlPool, TypeqlRepository, TypeqlResult,
};

#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Employment::employee as employments))]
struct Person {
    #[entity(id)]
    id: String,
    name: String,
    nickname: Option<String>,
    tags: BTreeSet<String>,
    age: Option<u8>,
    city: String,
    ratio: f64,
}

#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: String,
    name: String,
}

#[derive(Relation, Debug, Clone, PartialEq)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
    #[relation(role(Company))]
    employer: String,
    since: i64,
}

/// A backend that answers every query with the same rows, and keeps what it was asked.
#[derive(Clone, Default)]
struct Canned {
    rows: Vec<Row>,
    asked: Arc<Mutex<Vec<Query>>>,
}

#[async_trait]
impl Backend for Canned {
    async fn begin(
        &self,
        _kind: TransactionKind,
        _options: &fundamental_typeql::BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        Ok(Box::new(self.clone()))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        Ok(())
    }

    async fn schema(&self) -> TypeqlResult<String> {
        Ok(String::new())
    }

    async fn close(&self) {}
}

#[async_trait]
impl BackendTransaction for Canned {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        self.asked.lock().expect("asked").push(query.clone());
        Ok(Answer::Rows(self.rows.clone()))
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        Ok(())
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        Ok(())
    }
}

/// A repository of people over a backend that answers `rows`.
fn people_answering(rows: Vec<Row>) -> TypeqlRepository<'static, Person> {
    let backend = Canned {
        rows,
        ..Canned::default()
    };
    TypeqlPool::from_backend(backend).repository::<Person>()
}

fn people() -> TypeqlRepository<'static, Person> {
    people_answering(Vec::new())
}

/// The query, once the real grammar has parsed what a backend would send.
fn parsed(query: TypeqlResult<Query>) -> Query {
    let query = query.expect("lowered");
    let sent = query.to_typeql();
    if let Err(error) = typeql::parse_query(&sent) {
        panic!("the grammar refuses:\n{sent}\n{error}");
    }
    query
}

fn string(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn values(query: &Query) -> Vec<Value> {
    query
        .bindings()
        .iter()
        .map(|(_, value)| value.clone())
        .collect()
}

fn names(query: &Query) -> Vec<&str> {
    query
        .bindings()
        .iter()
        .map(|(name, _)| name.as_str())
        .collect()
}

const READ_ONE: &str = "match\n  $e has $a;\n  let $i0 = iid($e);";

#[test]
fn a_query_of_everything_matches_the_type_and_its_subtypes_then_reads_what_each_owns() {
    let query = parsed(people().query().to_query());

    assert_eq!(
        query.body(),
        format!("match\n  $e isa person;\n{READ_ONE}\nselect $i0, $a;")
    );
    assert!(query.bindings().is_empty());
}

#[test]
fn each_filter_adds_its_statements_and_binds_its_values_in_order() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.age.gte(18) & p.name.ne("Bob"))
            .filter(|p| p.ratio.lt(0.5))
            .to_query(),
    );

    assert_eq!(
        query.body(),
        format!(
            "match\n  $e isa person;\n  $e has person-age >= $v0;\n  \
             $e has person-name != $v1;\n  $e has person-ratio < $v2;\n{READ_ONE}\nselect $i0, $a;"
        )
    );
    assert_eq!(names(&query), ["v0", "v1", "v2"]);
    assert_eq!(
        values(&query),
        [Value::Integer(18), string("Bob"), Value::Double(0.5)]
    );
    assert!(
        query
            .to_typeql()
            .starts_with("given $v0: integer, $v1: string, $v2: double;\nmatch")
    );
}

#[test]
fn or_and_not_are_blocks_of_the_one_match() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.nickname.is_none() | !p.tags.contains("x"))
            .filter(|p| !(p.age.lt(18) | p.city.one_of(["Paris", "Rome"])))
            .to_query(),
    );

    assert_eq!(
        query.body(),
        format!(
            "match\n  $e isa person;\n  \
             {{ not {{ $e has person-nickname $_; }}; }} or \
             {{ not {{ $e has person-tags == $v0; }}; }};\n  \
             not {{ {{ $e has person-age < $v1; }} or {{ $e has person-city == $v2; }} or \
             {{ $e has person-city == $v3; }}; }};\n{READ_ONE}\nselect $i0, $a;"
        )
    );
    assert_eq!(
        values(&query),
        [
            string("x"),
            Value::Integer(18),
            string("Paris"),
            string("Rome")
        ]
    );
}

#[test]
fn text_is_searched_by_a_bound_part_a_bound_range_and_a_literal_regex() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.name.contains("d") & p.name.starts_with("A") & p.city.like("^[A-Z]\\w+$"))
            .to_query(),
    );

    assert_eq!(
        query.body(),
        format!(
            "match\n  $e isa person;\n  $e has person-name contains $v0;\n  \
             $e has person-name $f0;\n  $f0 >= $v1;\n  $f0 < $v2;\n  \
             $e has person-city like \"^[A-Z]\\\\w+$\";\n{READ_ONE}\nselect $i0, $a;"
        )
    );
    assert_eq!(values(&query), [string("d"), string("A"), string("B")]);
}

#[test]
fn a_traversal_in_a_filter_is_matched_then_made_distinct() {
    let query = parsed(
        people()
            .query()
            .filter(|p| {
                p.employments()
                    .any(|e| e.since.gt(2020) & e.employer().any(|c| c.name.eq("Acme")))
            })
            .to_query(),
    );

    assert_eq!(
        query.body(),
        format!(
            "match\n  $e isa person;\n  $t0 isa employment, links (employee: $e);\n  \
             $t0 has employment-since > $v0;\n  $t0 links (employer: $t1);\n  \
             $t1 has company-name == $v1;\nselect $e;\ndistinct;\n{READ_ONE}\nselect $i0, $a;"
        )
    );
    assert_eq!(values(&query), [Value::Integer(2020), string("Acme")]);
}

#[test]
fn a_traversal_only_inside_a_not_needs_no_distinct() {
    let query = parsed(
        people()
            .query()
            .filter(|p| !p.employments().exists())
            .to_query(),
    );

    assert_eq!(
        query.body(),
        format!(
            "match\n  $e isa person;\n  not {{ $t0 isa employment, links (employee: $e); }};\n\
             {READ_ONE}\nselect $i0, $a;"
        )
    );
}

#[test]
fn the_whole_of_a_page_is_one_pipeline_sorted_before_and_after_it_is_read() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.age.gte(18) & p.name.starts_with("A"))
            .filter(|p| p.employments().any(|e| e.since.gt(2020)))
            .filter(|p| p.nickname.is_none() | !p.tags.contains("x"))
            .sort_by(|p| p.name.asc())
            .sort_by(|p| p.age.desc())
            .limit(20)
            .offset(40)
            .to_query(),
    );

    assert_eq!(
        query.to_typeql(),
        "given $v0: integer, $v1: string, $v2: string, $v3: integer, $v4: string;\n\
         match\n  \
         $e isa person;\n  \
         $e has person-age >= $v0;\n  \
         $e has person-name $f0;\n  \
         $f0 >= $v1;\n  \
         $f0 < $v2;\n  \
         $t0 isa employment, links (employee: $e);\n  \
         $t0 has employment-since > $v3;\n  \
         { not { $e has person-nickname $_; }; } or { not { $e has person-tags == $v4; }; };\n  \
         $e has person-name $s0;\n  \
         try { $e has person-age $s1; };\n\
         select $e, $s0, $s1;\n\
         distinct;\n\
         sort $s0 asc, $s1 desc;\n\
         offset 40;\n\
         limit 20;\n\
         match\n  \
         $e has $a;\n  \
         let $i0 = iid($e);\n\
         sort $s0 asc, $s1 desc;\n\
         select $i0, $a;"
    );
}

#[test]
fn a_join_selects_what_it_reaches_and_reads_each_part_of_each_answer() {
    let query = parsed(
        people()
            .query()
            .with(|p| p.employments())
            .with(|(_, employment)| employment.employer())
            .filter(|(_, employment, company)| company.name.eq("Acme") & employment.since.gte(2000))
            .sort_by(|(_, employment, _)| employment.since.desc())
            .to_query(),
    );

    assert_eq!(
        query.body(),
        "match\n  \
         $e isa person;\n  \
         $j1 isa employment, links (employee: $e);\n  \
         $j1 links (employer: $j2);\n  \
         $j2 has company-name == $v0;\n  \
         $j1 has employment-since >= $v1;\n  \
         $j1 has employment-since $s0;\n\
         sort $s0 desc;\n\
         match\n  \
         { $e has $a; let $part = 0; }\n  \
         or { $j1 has $a; let $part = 1; }\n  \
         or { $j1 links (employee: $p2); $p2 has person-id $a; let $part = 2; }\n  \
         or { $j1 links (employer: $p3); $p3 has company-id $a; let $part = 3; }\n  \
         or { $j2 has $a; let $part = 4; };\n  \
         let $i0 = iid($e);\n  \
         let $i1 = iid($j1);\n  \
         let $i2 = iid($j2);\n\
         sort $s0 desc;\n\
         select $i0, $i1, $i2, $part, $a;"
    );
    assert_eq!(values(&query), [string("Acme"), Value::Integer(2000)]);
}

#[test]
fn a_count_reduces_the_match_and_ignores_the_page() {
    let counted = people()
        .query()
        .filter(|p| p.age.gte(18))
        .sort_by(|p| p.name.asc())
        .limit(5)
        .count();
    let query = parsed(counted.to_query());

    assert_eq!(
        query.body(),
        "match\n  $e isa person;\n  $e has person-age >= $v0;\nreduce $n = count;"
    );
}

#[test]
fn a_count_over_a_traversal_counts_each_entity_once() {
    let counted = people()
        .query()
        .filter(|p| p.employments().exists())
        .count();
    let query = parsed(counted.to_query());

    assert_eq!(
        query.body(),
        "match\n  $e isa person;\n  $t0 isa employment, links (employee: $e);\n\
         select $e;\ndistinct;\nreduce $n = count;"
    );
}

#[test]
fn each_reduction_names_its_reducer_over_the_field_read_once() {
    let people = people();
    let body = |query: TypeqlResult<Query>| parsed(query).body().to_owned();
    let over = |reducer: &str, read: &str| {
        format!("match\n  $e isa person;\n  {read}\nreduce $n = {reducer}($x);")
    };
    let age = "try { $e has person-age $x; };";
    let ratio = "$e has person-ratio $x;";

    let query = people.query();
    assert_eq!(
        body(query.aggregate(|p| p.age.sum()).to_query()),
        over("sum", age)
    );
    assert_eq!(
        body(query.aggregate(|p| p.age.min()).to_query()),
        over("min", age)
    );
    assert_eq!(
        body(query.aggregate(|p| p.age.max()).to_query()),
        over("max", age)
    );
    assert_eq!(
        body(query.aggregate(|p| p.age.mean()).to_query()),
        over("mean", age)
    );
    assert_eq!(
        body(query.aggregate(|p| p.ratio.median()).to_query()),
        over("median", ratio)
    );
    assert_eq!(
        body(query.aggregate(|p| p.ratio.std()).to_query()),
        over("std", ratio)
    );
}

#[test]
fn a_grouped_count_groups_by_the_key_and_sorts_by_it() {
    let query = parsed(people().query().group_by(|p| &p.city).count().to_query());

    assert_eq!(
        query.body(),
        "match\n  $e isa person;\n  $e has person-city $g;\n\
         reduce $n = count groupby $g;\nsort $g asc;"
    );
}

#[test]
fn a_having_is_a_second_match_and_carries_its_bound_values_through_the_reduce() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.age.gte(18))
            .group_by(|p| &p.nickname)
            .aggregate(|p| p.ratio.mean())
            .having(|mean| mean.gt(0.25))
            .having(|mean| mean.lte(0.75))
            .to_query(),
    );

    assert_eq!(
        query.body(),
        "match\n  $e isa person;\n  $e has person-age >= $v0;\n  \
         try { $e has person-nickname $g; };\n  $e has person-ratio $x;\n\
         reduce $n = mean($x) groupby $g, $v1, $v2;\n\
         match\n  $n > $v1;\n  $n <= $v2;\nsort $g asc;"
    );
    assert_eq!(
        values(&query),
        [Value::Integer(18), Value::Double(0.25), Value::Double(0.75)]
    );
}

#[test]
fn a_grouped_reduction_over_a_traversal_keeps_what_it_reads_through_the_distinct() {
    let query = parsed(
        people()
            .query()
            .filter(|p| p.employments().exists())
            .group_by(|p| &p.city)
            .aggregate(|p| p.age.max())
            .having(|oldest| oldest.gte(65))
            .to_query(),
    );

    assert_eq!(
        query.body(),
        "match\n  $e isa person;\n  $t0 isa employment, links (employee: $e);\n  \
         $e has person-city $g;\n  try { $e has person-age $x; };\n\
         select $e, $g, $x, $v0;\ndistinct;\n\
         reduce $n = max($x) groupby $g, $v0;\nmatch\n  $n >= $v0;\nsort $g asc;"
    );
}

#[test]
fn a_hostile_value_is_bound_and_never_reaches_the_text() {
    let hostile = "\"; delete $e; $x isa person;\n#";
    let query = parsed(
        people()
            .query()
            .filter(|p| p.name.eq(hostile) | p.name.contains(hostile) | p.name.starts_with(hostile))
            .to_query(),
    );

    assert!(!query.to_typeql().contains("delete"));
    assert_eq!(values(&query)[0], string(hostile));
    assert_eq!(values(&query)[1], string(hostile));
    assert_eq!(values(&query)[2], string(hostile));
    assert_eq!(
        values(&query)[3],
        string("\"; delete $e; $x isa person;\n$"),
        "the end of the prefix's range"
    );
}

fn iid(iid: &str) -> Concept {
    Concept::Value(string(iid))
}

fn owned(label: &str, value: Value) -> Concept {
    Concept::Attribute {
        label: label.to_owned(),
        value,
    }
}

/// The rows a backend answers for one person, each under the person's `iid`.
fn person_rows(id: &str, person: &Person) -> Vec<Row> {
    let mut attributes = vec![
        ("person-id", string(&person.id)),
        ("person-name", string(&person.name)),
        ("person-city", string(&person.city)),
        ("person-ratio", Value::Double(person.ratio)),
    ];
    attributes.extend(
        person
            .nickname
            .iter()
            .map(|nick| ("person-nickname", string(nick))),
    );
    attributes.extend(person.tags.iter().map(|tag| ("person-tags", string(tag))));
    attributes.extend(
        person
            .age
            .map(|age| ("person-age", Value::Integer(i64::from(age)))),
    );
    attributes
        .into_iter()
        .map(|(label, value)| {
            Row::new(vec![
                ("i0".to_owned(), iid(id)),
                ("a".to_owned(), owned(label, value)),
            ])
        })
        .collect()
}

fn ada() -> Person {
    Person {
        id: "ada".to_owned(),
        name: "Ada".to_owned(),
        nickname: Some("countess".to_owned()),
        tags: BTreeSet::from(["engine".to_owned(), "notes".to_owned()]),
        age: Some(36),
        city: "London".to_owned(),
        ratio: 0.5,
    }
}

fn bob() -> Person {
    Person {
        id: "bob".to_owned(),
        name: "Bob".to_owned(),
        nickname: None,
        tags: BTreeSet::new(),
        age: None,
        city: "Paris".to_owned(),
        ratio: 0.0,
    }
}

#[tokio::test]
async fn the_rows_of_each_instance_become_one_entity_in_the_order_they_first_appear() {
    let mut rows = person_rows("0x2", &bob());
    rows.extend(person_rows("0x1", &ada()));
    let people = people_answering(rows);

    let read = people.query().all().await.expect("read");

    assert_eq!(read, [bob(), ada()]);
    assert_eq!(people.query().first().await.expect("read"), Some(bob()));
}

#[tokio::test]
async fn no_rows_are_no_entities() {
    let people = people();

    assert_eq!(people.query().all().await.expect("read"), []);
    assert_eq!(people.query().first().await.expect("read"), None);
}

#[tokio::test]
async fn rows_that_are_not_the_model_are_a_decode_error() {
    let rows = vec![Row::new(vec![
        ("i0".to_owned(), iid("0x1")),
        ("a".to_owned(), owned("person-name", string("Nameless"))),
    ])];

    let refused = people_answering(rows)
        .query()
        .all()
        .await
        .expect_err("no id");

    assert!(
        matches!(
            refused,
            TypeqlError::Decode {
                entity: "person",
                ..
            }
        ),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_joined_answer_is_a_tuple_read_part_by_part() {
    let ids = [("i0", iid("0x1")), ("i1", iid("0x7")), ("i2", iid("0x9"))];
    let part = |part: i64, label: &str, value: Value| {
        let mut columns: Vec<(String, Concept)> = ids
            .iter()
            .map(|(name, id)| ((*name).to_owned(), id.clone()))
            .collect();
        columns.push(("part".to_owned(), Concept::Value(Value::Integer(part))));
        columns.push(("a".to_owned(), owned(label, value)));
        Row::new(columns)
    };
    let mut rows: Vec<Row> = person_rows("0x1", &ada())
        .iter()
        .filter_map(|row| match row.get("a") {
            Some(Concept::Attribute { label, value }) => Some(part(0, label, value.clone())),
            _ => None,
        })
        .collect();
    rows.push(part(1, "employment-since", Value::Integer(1843)));
    rows.push(part(2, "person-id", string("ada")));
    rows.push(part(3, "company-id", string("acme")));
    rows.push(part(4, "company-id", string("acme")));
    rows.push(part(4, "company-name", string("Acme")));

    let read = people_answering(rows)
        .query()
        .with(|p| p.employments())
        .with(|(_, employment)| employment.employer())
        .all()
        .await
        .expect("read");

    let employment = Employment {
        employee: "ada".to_owned(),
        employer: "acme".to_owned(),
        since: 1843,
    };
    let acme = Company {
        id: "acme".to_owned(),
        name: "Acme".to_owned(),
    };
    assert_eq!(read, [(ada(), employment, acme)]);
}

#[tokio::test]
async fn a_count_is_awaited_and_a_reduction_of_nothing_is_none() {
    let counted = Row::new(vec![("n".to_owned(), Concept::Value(Value::Integer(3)))]);
    let people = people_answering(vec![counted]);
    assert_eq!(people.query().count().await.expect("counted"), 3);
    let total: i64 = people
        .query()
        .aggregate(|p| p.age.sum())
        .await
        .expect("summed");
    assert_eq!(total, 3);

    let nothing = Row::new(vec![("n".to_owned(), Concept::None)]);
    let people = people_answering(vec![nothing]);
    let mean = people.query().aggregate(|p| p.age.mean()).await;
    assert_eq!(mean.expect("reduced"), None);
    let refused = people.query().count().await.expect_err("no count");
    assert!(
        matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
        "{refused:?}"
    );
    let no_row = people_answering(Vec::new()).query().count().await;
    assert!(
        matches!(no_row, Err(TypeqlError::UnexpectedAnswer { .. })),
        "{no_row:?}"
    );
}

#[tokio::test]
async fn each_group_is_its_key_and_its_reduced_value() {
    let group = |key: Concept, count: i64| {
        Row::new(vec![
            ("g".to_owned(), key),
            ("n".to_owned(), Concept::Value(Value::Integer(count))),
        ])
    };
    let rows = vec![
        group(Concept::None, 2),
        group(owned("person-nickname", string("countess")), 1),
    ];

    let by_nickname = people_answering(rows)
        .query()
        .group_by(|p| &p.nickname)
        .count()
        .all()
        .await
        .expect("grouped");

    assert_eq!(by_nickname, [(None, 2), (Some("countess".to_owned()), 1)]);
}

#[tokio::test]
async fn a_query_inside_a_transaction_runs_in_it() {
    let backend = Canned {
        rows: person_rows("0x1", &ada()),
        ..Canned::default()
    };
    let asked = Arc::clone(&backend.asked);
    let pool = TypeqlPool::from_backend(backend);
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");

    let read = tx
        .repository::<Person>()
        .query()
        .filter(|p| p.name.eq("Ada"))
        .all()
        .await
        .expect("read");

    assert_eq!(read, [ada()]);
    tx.rollback().await.expect("rolled back");
    let asked = asked.lock().expect("asked");
    assert_eq!(asked.len(), 1, "one query for the whole read");
    assert_eq!(asked[0].bindings(), [("v0".to_owned(), string("Ada"))]);
}

/// Models that are deleted by marking them, and one that is not.
mod soft_deleted {
    use fundamental_core::Error as _;
    use fundamental_macros::{Entity, Relation};
    use fundamental_typeql::{TypeqlPool, TypeqlRepository};

    use super::{Canned, parsed};

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(soft_delete, plays(Authorship::author))]
    struct Author {
        #[entity(id)]
        id: String,
        name: String,
    }

    #[derive(Entity, Debug, Clone, PartialEq)]
    #[entity(plays(Authorship::book))]
    struct Book {
        #[entity(id)]
        id: String,
        title: String,
    }

    #[derive(Relation, Debug, Clone, PartialEq)]
    #[relation(soft_delete)]
    struct Authorship {
        #[relation(role(Author))]
        author: String,
        #[relation(role(Book))]
        book: String,
        share: i64,
    }

    fn authors() -> TypeqlRepository<'static, Author> {
        TypeqlPool::from_backend(Canned::default()).repository::<Author>()
    }

    fn books() -> TypeqlRepository<'static, Book> {
        TypeqlPool::from_backend(Canned::default()).repository::<Book>()
    }

    const LIVE_AUTHORSHIP: &str = "not { $t0 has authorship-deleted-at $_; }; \
         not { $t0 links ($d_t0); $d_t0 has author-deleted-at $_; };";

    #[test]
    fn a_query_of_a_soft_deletable_model_denies_the_marker_of_its_root() {
        let query = parsed(
            authors()
                .query()
                .filter(|a| a.name.eq("Ada"))
                .count()
                .to_query(),
        );

        assert_eq!(
            query.body(),
            "match\n  $e isa author;\n  not { $e has author-deleted-at $_; };\n  \
             $e has author-name == $v0;\nreduce $n = count;"
        );
    }

    #[test]
    fn a_traversal_denies_a_deleted_relation_any_deleted_player_and_a_deleted_entity() {
        let written_by_ada = books().query().filter(|b| {
            b.authorship_book()
                .any(|w| w.author().any(|a| a.name.eq("Ada")))
        });
        let query = parsed(written_by_ada.count().to_query());

        assert_eq!(
            query.body(),
            format!(
                "match\n  $e isa book;\n  \
                 $t0 isa authorship, links (book: $e); {LIVE_AUTHORSHIP}\n  \
                 $t0 links (author: $t1); not {{ $t1 has author-deleted-at $_; }};\n  \
                 $t1 has author-name == $v0;\nselect $e;\ndistinct;\nreduce $n = count;"
            )
        );
    }

    #[test]
    fn a_denied_traversal_keeps_its_denials_inside_the_not() {
        let unwritten = books().query().filter(|b| !b.authorship_book().exists());
        let query = parsed(unwritten.count().to_query());

        assert_eq!(
            query.body(),
            format!(
                "match\n  $e isa book;\n  \
                 not {{ $t0 isa authorship, links (book: $e); {LIVE_AUTHORSHIP} }};\n\
                 reduce $n = count;"
            )
        );
    }

    #[test]
    fn a_join_denies_what_a_traversal_does() {
        let joined = books()
            .query()
            .with(|b| b.authorship_book())
            .with(|(_, w)| w.author());
        let query = parsed(joined.count().to_query());

        assert_eq!(
            query.body(),
            "match\n  $e isa book;\n  \
             $j1 isa authorship, links (book: $e); not { $j1 has authorship-deleted-at $_; }; \
             not { $j1 links ($d_j1); $d_j1 has author-deleted-at $_; };\n  \
             $j1 links (author: $j2); not { $j2 has author-deleted-at $_; };\n\
             reduce $n = count;"
        );
    }

    #[test]
    fn a_query_with_the_deleted_denies_nothing() {
        let joined = authors()
            .query()
            .with_deleted()
            .with(|a| a.authorship_author());
        let query = parsed(joined.count().to_query());

        assert_eq!(
            query.body(),
            "match\n  $e isa author;\n  $j1 isa authorship, links (author: $e);\n\
             reduce $n = count;"
        );
        let from_repository = authors().with_deleted().query().count();
        assert_eq!(
            parsed(from_repository.to_query()).body(),
            "match\n  $e isa author;\nreduce $n = count;"
        );
    }

    #[test]
    fn a_query_of_only_the_deleted_asks_the_root_for_its_marker_and_reads_the_rest_whole() {
        let joined = authors()
            .query()
            .only_deleted()
            .with(|a| a.authorship_author());
        let query = parsed(joined.count().to_query());

        assert_eq!(
            query.body(),
            "match\n  $e isa author;\n  $e has author-deleted-at $_;\n  \
             $j1 isa authorship, links (author: $e);\nreduce $n = count;"
        );
    }

    #[test]
    fn only_the_deleted_of_a_model_that_is_not_soft_deletable_is_refused() {
        let refused = books().query().only_deleted().to_query();

        let refused = refused.expect_err("no marker");
        assert_eq!(refused.error_code(), "TYPEQL_030", "{refused:?}");
        let plain = parsed(books().query().with_deleted().count().to_query());
        assert_eq!(plain.body(), "match\n  $e isa book;\nreduce $n = count;");
    }
}

/// A model with encrypted fields: what is written for it, and what a query can ask of it.
mod encrypted {
    use std::sync::Arc;

    use fundamental_core::Error as _;
    use fundamental_core::model::typeql::Value;
    use fundamental_core::secrets::SecretString;
    use fundamental_encryption::{EncryptedBytes, KeyManager, decode_envelope};
    use fundamental_macros::Entity;
    use fundamental_typeql::{Query, TypeqlPool};

    use super::{Canned, names, parsed, string};

    #[derive(Entity, Clone)]
    struct Patient {
        #[entity(id)]
        id: String,
        name: String,
        #[entity(encrypted = "pii")]
        diagnosis: SecretString,
        insurance: Option<SecretString>,
    }

    fn ada() -> Patient {
        Patient {
            id: "p1".to_owned(),
            name: "Ada".to_owned(),
            diagnosis: SecretString::new("influenza".to_owned()),
            insurance: None,
        }
    }

    /// A pool that answers nothing, and what it was asked.
    fn asked_of() -> (TypeqlPool, Arc<std::sync::Mutex<Vec<Query>>>) {
        let backend = Canned::default();
        let asked = Arc::clone(&backend.asked);
        (TypeqlPool::from_backend(backend), asked)
    }

    fn keyed(pool: TypeqlPool) -> TypeqlPool {
        let keys = KeyManager::builder()
            .with_local_key("pii", &[1; 32])
            .with_local_key("default", &[2; 32]);
        pool.with_key_manager(Arc::new(keys.build().expect("keys")))
    }

    #[tokio::test]
    async fn an_insert_binds_the_envelope_of_a_secret_and_never_its_plaintext() {
        let (pool, asked) = asked_of();
        let stored = keyed(pool).repository::<Patient>().insert(&ada()).await;
        stored.expect("stored");

        let asked = asked.lock().expect("asked");
        let insert = parsed(Ok(asked[0].clone()));
        assert_eq!(
            insert.body(),
            "insert $e isa patient, has patient-id == $v0, has patient-name == $v1, \
             has patient-diagnosis == $v2;"
        );
        assert_eq!(names(&insert), ["v0", "v1", "v2"]);
        let bound = insert.bindings();
        assert_eq!((&bound[0].1, &bound[1].1), (&string("p1"), &string("Ada")));
        let Value::String(envelope) = &bound[2].1 else {
            panic!("a secret is bound as a string: {bound:?}");
        };
        assert!(!insert.to_typeql().contains("influenza"));
        let sealed: EncryptedBytes = decode_envelope(envelope).expect("an envelope");
        assert_eq!((sealed.key_id(), sealed.key_version()), ("pii", 1));
    }

    #[tokio::test]
    async fn with_no_key_manager_nothing_is_sent() {
        let (pool, asked) = asked_of();

        let refused = pool.repository::<Patient>().insert(&ada()).await;

        let refused = refused.expect_err("no key manager");
        assert_eq!(refused.error_code(), "TYPEQL_031", "{refused:?}");
        assert_eq!(
            refused.developer_message().as_deref(),
            Some(
                "`patient` holds the encrypted `patient-diagnosis`, and its pool has no key \
                 manager: attach one with `with_key_manager`, which the `encryption` feature adds"
            )
        );
        assert!(asked.lock().expect("asked").is_empty());
    }

    #[test]
    fn a_query_asks_whether_an_encrypted_field_holds_a_value_and_nothing_of_the_value() {
        let (pool, _) = asked_of();
        let patients = pool.repository::<Patient>();
        let uninsured = patients.query().filter(|p| p.insurance.is_none());
        let query = parsed(uninsured.count().to_query());

        assert_eq!(
            query.body(),
            "match\n  $e isa patient;\n  not { $e has patient-insurance $_; };\n\
             reduce $n = count;"
        );
        assert!(query.bindings().is_empty());
    }
}
