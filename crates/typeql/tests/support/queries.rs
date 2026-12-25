//! What a typed query owes on every TypeDB backend, as bodies that take a pool.

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate};
use fundamental_core::model::typeql::query::{Predicate, Queryable};
use fundamental_core::model::typeql::{OwnedField, Value};
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::{Query, TransactionKind, TypeqlPool};

use super::{Email, Person, Stage, ada, defined, plain};

/// Someone who may be employed.
#[derive(Entity, Debug, Clone, PartialEq, Eq)]
#[entity(plays(Employment::employee as employments))]
pub struct Employee {
    #[entity(id)]
    pub id: String,
    pub name: String,
}

/// Who employs.
#[derive(Entity, Debug, Clone, PartialEq, Eq)]
#[entity(plays(Employment::employer))]
pub struct Company {
    #[entity(id)]
    pub id: String,
    pub name: String,
}

/// One employee's time at one company. It has no key of its own.
#[derive(Relation, Debug, Clone, PartialEq, Eq)]
pub struct Employment {
    #[relation(role(Employee))]
    pub employee: String,
    #[relation(role(Company))]
    pub employer: String,
    pub since: i64,
}

/// A model the cases tell apart by its name.
trait Named {
    fn name(&self) -> &str;
}

impl Named for Person {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for Employee {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for Company {
    fn name(&self) -> &str {
        &self.name
    }
}

/// A condition on the fields `F` of a model.
type Condition<F> = Box<dyn Fn(&F) -> Predicate>;

/// A condition, and the names of those it keeps, in name order.
struct Case<M: Queryable> {
    condition: Condition<M::Fields>,
    keeps: Vec<&'static str>,
}

/// `condition` keeps exactly those named `names`.
fn keeps<M: Queryable, const N: usize>(
    condition: impl Fn(&M::Fields) -> Predicate + 'static,
    names: [&'static str; N],
) -> Case<M> {
    Case {
        condition: Box::new(condition),
        keeps: names.to_vec(),
    }
}

/// The people `condition` keeps are exactly those named `names`.
fn people<const N: usize>(
    condition: impl Fn(&<Person as Queryable>::Fields) -> Predicate + 'static,
    names: [&'static str; N],
) -> Case<Person> {
    keeps(condition, names)
}

/// The employees `condition` keeps are exactly those named `names`.
fn employees<const N: usize>(
    condition: impl Fn(&<Employee as Queryable>::Fields) -> Predicate + 'static,
    names: [&'static str; N],
) -> Case<Employee> {
    keeps(condition, names)
}

/// The companies `condition` keeps are exactly those named `names`.
fn companies<const N: usize>(
    condition: impl Fn(&<Company as Queryable>::Fields) -> Predicate + 'static,
    names: [&'static str; N],
) -> Case<Company> {
    keeps(condition, names)
}

/// Asserts that each of `cases` keeps whom it says, of the `M`s stored.
async fn each_keeps<M>(pool: &TypeqlPool, cases: Vec<Case<M>>)
where
    M: Queryable + TypeqlEntity + Named,
    M::Id: OwnedField,
{
    for (index, case) in cases.into_iter().enumerate() {
        let query = pool.repository::<M>().query().filter(&case.condition);
        let sent = query.to_query().expect("lowered").to_typeql();
        let kept = query.all().await.expect("queried");
        let mut names: Vec<&str> = kept.iter().map(Named::name).collect();
        names.sort_unstable();
        assert_eq!(names, case.keeps, "case {index}:\n{sent}");
    }
}

/// Ada, Bob, Carl and Dora, stored: one with every field set, one with none, and two between.
async fn four_people(pool: &TypeqlPool) -> [Person; 4] {
    defined(pool).await;
    let mut carl = plain("Carl");
    carl.age = Some(17);
    carl.ratio = 0.25;
    carl.tags = BTreeSet::from(["x".to_owned()]);
    let mut dora = plain("Dora");
    dora.age = Some(70);
    dora.ratio = 1.0;
    dora.active = true;
    dora.stage = Stage("live".to_owned());
    let people = [ada(), plain("Bob"), carl, dora];
    pool.repository::<Person>()
        .insert_many(&people)
        .await
        .expect("stored");
    people
}

/// The names of `people`, in the order they were answered.
fn names(people: &[Person]) -> Vec<&str> {
    people.iter().map(|person| person.name.as_str()).collect()
}

pub async fn a_typed_query_compares_numbers_and_text(pool: TypeqlPool) {
    four_people(&pool).await;
    let cases = vec![
        people(|p| p.age.gte(18), ["Ada", "Dora"]),
        people(|p| p.age.gt(36), ["Dora"]),
        people(|p| p.age.lt(18), ["Carl"]),
        people(|p| p.age.lte(36), ["Ada", "Carl"]),
        people(|p| p.age.eq(36), ["Ada"]),
        people(|p| p.ratio.gt(0.25), ["Ada", "Dora"]),
        people(|p| p.ratio.eq(0.0), ["Bob"]),
        people(|p| p.name.ne("Ada"), ["Bob", "Carl", "Dora"]),
        people(|p| p.name.gt("Bob"), ["Carl", "Dora"]),
        people(|p| p.name.one_of(["Ada", "Dora", "Zed"]), ["Ada", "Dora"]),
        people(|p| p.name.one_of(Vec::<String>::new()), []),
    ];

    each_keeps::<Person>(&pool, cases).await;
}

pub async fn a_typed_query_compares_flags_ids_dates_and_shared_attributes(pool: TypeqlPool) {
    let [ada, ..] = four_people(&pool).await;
    let (id, email) = (ada.id, ada.email);
    let century = NaiveDate::from_ymd_opt(1900, 1, 1).expect("a date");
    let seen = DateTime::from_timestamp(1_700_000_000, 0).expect("a time");
    let cases = vec![
        people(|p| p.active.eq(true), ["Ada", "Dora"]),
        people(move |p| p.id.eq(id), ["Ada"]),
        people(move |p| p.email.eq(&email), ["Ada"]),
        people(|p| p.email.eq(Email("x@y".to_owned())), []),
        people(|p| p.stage.eq(Stage("live".to_owned())), ["Ada", "Dora"]),
        people(move |p| p.born.lt(century), ["Ada"]),
        people(move |p| p.born.gte(century), []),
        people(move |p| p.seen_at.gte(seen), ["Ada"]),
    ];

    each_keeps::<Person>(&pool, cases).await;
}

pub async fn a_typed_query_combines_conditions_with_and_or_and_not(pool: TypeqlPool) {
    four_people(&pool).await;
    let cases = vec![
        people(|p| p.age.gte(65) | p.name.eq("Bob"), ["Bob", "Dora"]),
        people(|p| !p.active.eq(true), ["Bob", "Carl"]),
        people(
            |p| (p.age.lt(18) | p.age.gt(65)) & !p.name.eq("Dora"),
            ["Carl"],
        ),
        people(|p| !(p.age.lt(18) | p.name.eq("Ada")), ["Bob", "Dora"]),
        people(
            |p| p.age.gte(18) & p.ratio.lt(1.0) | p.name.eq("Carl"),
            ["Ada", "Carl"],
        ),
        people(|p| !!p.name.eq("Ada"), ["Ada"]),
    ];
    each_keeps::<Person>(&pool, cases).await;

    let two_filters = pool
        .repository::<Person>()
        .query()
        .filter(|p| p.active.eq(true))
        .filter(|p| p.age.gt(36))
        .all()
        .await
        .expect("queried");
    assert_eq!(names(&two_filters), ["Dora"]);
}

pub async fn a_typed_query_asks_whether_an_optional_or_a_set_field_holds_a_value(pool: TypeqlPool) {
    four_people(&pool).await;
    let cases = vec![
        people(|p| p.nickname.is_none(), ["Bob", "Carl", "Dora"]),
        people(|p| p.nickname.is_some(), ["Ada"]),
        // No age is not 36 either.
        people(|p| p.age.ne(36), ["Bob", "Carl", "Dora"]),
        people(|p| p.tags.contains("x"), ["Carl"]),
        people(|p| p.tags.contains("notes"), ["Ada"]),
        people(|p| p.tags.is_empty(), ["Bob", "Dora"]),
        people(|p| !p.tags.is_empty(), ["Ada", "Carl"]),
        people(
            |p| p.nickname.is_some() | !p.tags.contains("x"),
            ["Ada", "Bob", "Dora"],
        ),
    ];
    each_keeps::<Person>(&pool, cases).await;

    let everyone = pool.repository::<Person>().query().all().await;
    assert_eq!(
        everyone.expect("queried").len(),
        4,
        "an entity with two tags is one answer"
    );
}

pub async fn a_typed_query_searches_text_by_part_prefix_and_regex(pool: TypeqlPool) {
    four_people(&pool).await;
    let cases = vec![
        // `contains` ignores case.
        people(|p| p.name.contains("AR"), ["Carl"]),
        people(|p| p.name.starts_with("D"), ["Dora"]),
        people(|p| p.name.starts_with("d"), []),
        people(|p| p.name.starts_with(""), ["Ada", "Bob", "Carl", "Dora"]),
        people(|p| p.nickname.starts_with("the "), ["Ada"]),
        people(|p| p.name.like("^[AB].*$"), ["Ada", "Bob"]),
        people(|p| p.name.like("^\\w{4}$"), ["Carl", "Dora"]),
    ];

    each_keeps::<Person>(&pool, cases).await;
}

pub async fn a_typed_query_sorts_its_answers(pool: TypeqlPool) {
    four_people(&pool).await;
    let people = pool.repository::<Person>();

    let by_name = people.query().sort_by(|p| p.name.desc()).all().await;
    assert_eq!(
        names(&by_name.expect("queried")),
        ["Dora", "Carl", "Bob", "Ada"]
    );
    let youngest = people.query().sort_by(|p| p.age.asc()).all().await;
    assert_eq!(
        names(&youngest.expect("queried")),
        ["Bob", "Carl", "Ada", "Dora"],
        "no age comes first"
    );
    let two_keys = people
        .query()
        .sort_by(|p| p.nickname.asc())
        .sort_by(|p| p.name.desc())
        .all()
        .await;
    assert_eq!(
        names(&two_keys.expect("queried")),
        ["Dora", "Carl", "Bob", "Ada"]
    );
}

pub async fn a_typed_query_pages_its_answers(pool: TypeqlPool) {
    four_people(&pool).await;
    let people = pool.repository::<Person>();
    let by_name = || people.query().sort_by(|p| p.name.asc());

    let page = by_name().limit(2).offset(1).all().await;
    assert_eq!(names(&page.expect("queried")), ["Bob", "Carl"]);
    let past_the_end = by_name().offset(9).all().await;
    assert_eq!(past_the_end.expect("queried"), []);
    let first = people.query().sort_by(|p| p.ratio.desc()).first().await;
    let first = first.expect("queried").map(|person| person.name);
    assert_eq!(first.as_deref(), Some("Dora"));
}

pub async fn a_typed_query_reads_whole_entities(pool: TypeqlPool) {
    let [ada, bob, ..] = four_people(&pool).await;

    let read = pool
        .repository::<Person>()
        .query()
        .filter(|p| p.name.one_of(["Ada", "Bob"]))
        .sort_by(|p| p.name.asc())
        .all()
        .await
        .expect("queried");

    assert_eq!(read, [ada, bob]);
}

pub async fn a_typed_query_with_no_answer_is_empty(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();

    assert_eq!(people.query().all().await.expect("queried"), []);
    assert_eq!(people.query().first().await.expect("queried"), None);
    let groups = people.query().group_by(|p| &p.name).count().all().await;
    assert_eq!(groups.expect("grouped"), []);
}

pub async fn a_typed_query_of_nothing_counts_zero_and_reduces_to_none(pool: TypeqlPool) {
    defined(&pool).await;
    let query = pool.repository::<Person>().query();

    assert_eq!(query.count().await.expect("counted"), 0);
    let total = query.aggregate(|p| p.age.sum()).await;
    assert_eq!(total.expect("summed"), 0);
    let mean = query.aggregate(|p| p.age.mean()).await;
    assert_eq!(mean.expect("reduced"), None);
    let oldest = query.aggregate(|p| p.age.max()).await;
    assert_eq!(oldest.expect("reduced"), None);
}

/// A name with everything a query's text could trip over.
const HOSTILE: &str = "it's \"quoted\"; $x isa person; delete $e;\nline two \\ and a tab\t.";

pub async fn a_typed_query_binds_values_with_quotes_dollars_and_newlines(pool: TypeqlPool) {
    four_people(&pool).await;
    let stored = pool.repository::<Person>();
    let mut person = plain("Hostile");
    person.name = HOSTILE.to_owned();
    person.tags = BTreeSet::from(["\"".to_owned(), "$tag".to_owned(), "a\nb".to_owned()]);
    stored.insert(&person).await.expect("stored as written");
    let cases = vec![
        people(|p| p.name.eq(HOSTILE), [HOSTILE]),
        people(
            |p| {
                p.name
                    .contains("\"quoted\"; $x isa person; delete $e;\nline")
            },
            [HOSTILE],
        ),
        people(|p| p.name.starts_with("it's \"quoted\"; $x"), [HOSTILE]),
        people(|p| p.tags.contains("\""), [HOSTILE]),
        people(|p| p.tags.contains("$tag"), [HOSTILE]),
        people(|p| p.tags.contains("a\nb"), [HOSTILE]),
        people(
            |p| p.name.like("^it's \"quoted\"; \\$x [\\s\\S]*$"),
            [HOSTILE],
        ),
    ];

    each_keeps::<Person>(&pool, cases).await;
    assert_eq!(stored.query().count().await.expect("counted"), 5);
}

pub async fn a_typed_query_counts_and_sums(pool: TypeqlPool) {
    four_people(&pool).await;
    let people = pool.repository::<Person>();
    let query = people.query();

    assert_eq!(query.count().await.expect("counted"), 4);
    let adults = people.query().filter(|p| p.age.gte(18)).limit(1);
    assert_eq!(
        adults.count().await.expect("counted"),
        2,
        "a count ignores the page"
    );
    assert_eq!(query.aggregate(|p| p.age.sum()).await.expect("summed"), 123);
    let ratios = query.aggregate(|p| p.ratio.sum()).await.expect("summed");
    assert!((ratios - 1.75).abs() < 1e-9, "{ratios}");
}

pub async fn a_typed_query_reduces_to_the_least_the_greatest_and_the_middle(pool: TypeqlPool) {
    four_people(&pool).await;
    let people = pool.repository::<Person>();
    let query = people.query();

    let youngest = query.aggregate(|p| p.age.min()).await;
    assert_eq!(youngest.expect("reduced"), Some(17));
    let oldest = query.aggregate(|p| p.age.max()).await;
    assert_eq!(oldest.expect("reduced"), Some(70));
    let first = query.aggregate(|p| p.name.min()).await.expect("reduced");
    assert_eq!(first.as_deref(), Some("Ada"));
    let mean = query.aggregate(|p| p.age.mean()).await;
    assert_eq!(mean.expect("reduced"), Some(41.0));
    let median = query.aggregate(|p| p.ratio.median()).await;
    assert_eq!(median.expect("reduced"), Some(0.375));
    let spread = query.aggregate(|p| p.ratio.std()).await.expect("reduced");
    assert!(spread.is_some_and(|spread| spread > 0.0), "{spread:?}");
}

pub async fn a_typed_query_groups_its_answers(pool: TypeqlPool) {
    four_people(&pool).await;
    let query = pool.repository::<Person>().query();
    let (draft, live) = (Stage("draft".to_owned()), Stage("live".to_owned()));

    let by_stage = query.group_by(|p| &p.stage).count().all().await;
    assert_eq!(
        by_stage.expect("grouped"),
        [(draft.clone(), 2), (live.clone(), 2)]
    );
    let by_nickname = query.group_by(|p| &p.nickname).count().all().await;
    assert_eq!(
        by_nickname.expect("grouped"),
        [(None, 3), (Some("the countess".to_owned()), 1)]
    );
    let oldest = query.group_by(|p| &p.stage).aggregate(|p| p.age.max());
    assert_eq!(
        oldest.all().await.expect("grouped"),
        [(draft, Some(17)), (live.clone(), Some(70))]
    );
    let adults = pool
        .repository::<Person>()
        .query()
        .filter(|p| p.age.gte(18));
    let by_stage = adults.group_by(|p| &p.stage).count().all().await;
    assert_eq!(by_stage.expect("grouped"), [(live, 2)]);
}

pub async fn a_typed_query_keeps_the_groups_a_having_admits(pool: TypeqlPool) {
    four_people(&pool).await;
    let query = pool.repository::<Person>().query();

    let heavy = query
        .group_by(|p| &p.stage)
        .aggregate(|p| p.ratio.sum())
        .having(|sum| sum.gt(1.0));
    assert_eq!(
        heavy.all().await.expect("grouped"),
        [(Stage("live".to_owned()), 1.5)]
    );
    let crowded = query
        .group_by(|p| &p.nickname)
        .count()
        .having(|people| people.gte(3));
    assert_eq!(crowded.all().await.expect("grouped"), [(None, 3)]);
    let nobody = query
        .group_by(|p| &p.stage)
        .count()
        .having(|people| people.gt(2))
        .having(|people| people.lt(9));
    assert_eq!(nobody.all().await.expect("grouped"), []);
}

fn employee(name: &str) -> Employee {
    Employee {
        id: name.to_lowercase(),
        name: name.to_owned(),
    }
}

fn company(name: &str) -> Company {
    Company {
        id: name.to_lowercase(),
        name: name.to_owned(),
    }
}

fn employment(employee: &str, employer: &str, since: i64) -> Employment {
    Employment {
        employee: employee.to_owned(),
        employer: employer.to_owned(),
        since,
    }
}

/// Runs `query` in a transaction of `kind` of its own, and commits it.
async fn run(pool: &TypeqlPool, kind: TransactionKind, query: Query) {
    let tx = pool.begin(kind).await.expect("begun");
    tx.query(&query).await.expect("run");
    tx.commit().await.expect("committed");
}

/// Declares what an employee, a company and an employment are.
async fn define_employment(pool: &TypeqlPool) {
    let attributes = [
        <Employee as TypeqlEntity>::ATTRIBUTES,
        <Company as TypeqlEntity>::ATTRIBUTES,
        <Employment as TypeqlRelation>::ATTRIBUTES,
    ];
    let mut statements: Vec<String> = attributes
        .into_iter()
        .flatten()
        .map(ToString::to_string)
        .collect();
    statements.push(<Employment as TypeqlRelation>::TYPE.to_string());
    statements.push(<Employee as TypeqlEntity>::TYPE.to_string());
    statements.push(<Company as TypeqlEntity>::TYPE.to_string());
    let define = Query::new(format!("define\n{}", statements.join("\n")));
    run(pool, TransactionKind::Schema, define).await;
}

/// Ann at Acme since 2019 and at Bolt since 2021, Ben at Acme since 2022, and Cat nowhere.
async fn a_staffed_database(pool: &TypeqlPool) {
    define_employment(pool).await;
    let employees = ["Ann", "Ben", "Cat"].map(employee);
    let stored = pool.repository::<Employee>().insert_many(&employees).await;
    stored.expect("stored");
    let companies = ["Acme", "Bolt"].map(company);
    let stored = pool.repository::<Company>().insert_many(&companies).await;
    stored.expect("stored");
    let employments = [
        ("ann", "acme", 2019),
        ("ann", "bolt", 2021),
        ("ben", "acme", 2022),
    ];
    for (who, at, since) in employments {
        let insert = Query::new(
            "match $p isa employee, has employee-id == $who; \
             $c isa company, has company-id == $at; \
             insert $r isa employment, links (employee: $p, employer: $c), \
             has employment-since == $since;",
        )
        .bind("who", Value::String(who.to_owned()))
        .bind("at", Value::String(at.to_owned()))
        .bind("since", Value::Integer(since));
        run(pool, TransactionKind::Write, insert).await;
    }
}

pub async fn a_typed_query_filters_by_what_a_relation_leads_to(pool: TypeqlPool) {
    a_staffed_database(&pool).await;
    let cases = vec![
        employees(|p| p.employments().exists(), ["Ann", "Ben"]),
        employees(|p| !p.employments().exists(), ["Cat"]),
        // Two employments that match are one answer.
        employees(
            |p| p.employments().any(|e| e.since.gt(2018)),
            ["Ann", "Ben"],
        ),
        employees(|p| p.employments().any(|e| e.since.lt(2020)), ["Ann"]),
        employees(
            |p| {
                p.employments()
                    .any(|e| e.employer().any(|c| c.name.eq("Bolt")))
            },
            ["Ann"],
        ),
        employees(
            |p| p.name.eq("Cat") | p.employments().any(|e| e.since.gte(2022)),
            ["Ben", "Cat"],
        ),
        employees(
            |p| {
                !p.employments()
                    .any(|e| e.employer().any(|c| c.name.eq("Acme")))
            },
            ["Cat"],
        ),
    ];
    each_keeps::<Employee>(&pool, cases).await;

    let employers = vec![companies(
        |c| {
            c.employment_employer()
                .any(|e| e.employee().any(|p| p.name.eq("Ann")) & e.since.gt(2020))
        },
        ["Bolt"],
    )];
    each_keeps::<Company>(&pool, employers).await;
}

pub async fn a_typed_query_through_a_relation_counts_and_pages_each_entity_once(pool: TypeqlPool) {
    a_staffed_database(&pool).await;
    let employed = pool
        .repository::<Employee>()
        .query()
        .filter(|p| p.employments().any(|e| e.since.gt(2018)));

    assert_eq!(employed.count().await.expect("counted"), 2);
    let by_name = employed.group_by(|p| &p.name).count().all().await;
    assert_eq!(
        by_name.expect("grouped"),
        [("Ann".to_owned(), 1), ("Ben".to_owned(), 1)]
    );
    let page = employed.sort_by(|p| p.name.desc()).limit(1).all().await;
    assert_eq!(page.expect("queried"), [employee("Ben")]);
}

pub async fn a_typed_query_joins_what_a_relation_leads_to_into_tuples(pool: TypeqlPool) {
    a_staffed_database(&pool).await;
    let employees = pool.repository::<Employee>();

    let everything = employees
        .query()
        .with(|p| p.employments())
        .with(|(_, employment)| employment.employer())
        .sort_by(|(p, _, _)| p.name.asc())
        .sort_by(|(_, employment, _)| employment.since.asc())
        .all()
        .await
        .expect("queried");
    assert_eq!(
        everything,
        [
            (
                employee("Ann"),
                employment("ann", "acme", 2019),
                company("Acme")
            ),
            (
                employee("Ann"),
                employment("ann", "bolt", 2021),
                company("Bolt")
            ),
            (
                employee("Ben"),
                employment("ben", "acme", 2022),
                company("Acme")
            ),
        ]
    );

    let latest = employees
        .query()
        .with(|p| p.employments())
        .filter(|(_, employment)| employment.since.gte(2021))
        .sort_by(|(_, employment)| employment.since.desc())
        .first()
        .await
        .expect("queried");
    assert_eq!(
        latest,
        Some((employee("Ben"), employment("ben", "acme", 2022)))
    );
}

pub async fn a_typed_query_reduces_and_filters_what_it_joined(pool: TypeqlPool) {
    a_staffed_database(&pool).await;
    let joined = pool
        .repository::<Employee>()
        .query()
        .with(|p| p.employments());

    assert_eq!(joined.count().await.expect("counted"), 3);
    let earliest = joined.aggregate(|(_, employment)| employment.since.min());
    assert_eq!(earliest.await.expect("reduced"), Some(2019));
    let each = joined.group_by(|(p, _)| &p.name).count().all().await;
    assert_eq!(
        each.expect("grouped"),
        [("Ann".to_owned(), 2), ("Ben".to_owned(), 1)]
    );
    let at_bolt = joined
        .with(|(_, employment)| employment.employer())
        .filter(|(_, _, c)| c.name.eq("Bolt"))
        .all()
        .await
        .expect("queried");
    assert_eq!(
        at_bolt,
        [(
            employee("Ann"),
            employment("ann", "bolt", 2021),
            company("Bolt")
        )]
    );
}

pub async fn a_typed_query_inside_a_transaction_sees_what_it_wrote(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    let people = tx.repository::<Person>();
    people.insert(&ada).await.expect("stored");

    let adults = people.query().filter(|p| p.age.gte(18));
    assert_eq!(adults.all().await.expect("queried"), [ada]);
    assert_eq!(adults.count().await.expect("counted"), 1);
    let by_stage = adults.group_by(|p| &p.stage).count().all().await;
    assert_eq!(by_stage.expect("grouped"), [(Stage("live".to_owned()), 1)]);
    tx.rollback().await.expect("rolled back");

    let kept = pool.repository::<Person>().query().count().await;
    assert_eq!(kept.expect("counted"), 0, "the insert was rolled back");
}
