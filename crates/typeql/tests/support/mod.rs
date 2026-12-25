//! The behaviour every TypeDB backend owes a repository, as bodies that take a pool.
//!
//! Each body is handed a pool on an empty database of its own. A test binary supplies the
//! pool and lists the cases once, with [`entity_cases`]; [`relations`] holds the cases of a
//! relation repository, [`inheritance`] those of models that inherit, [`raw`] those of
//! hand-written TypeQL, [`soft_delete`] those of models that are deleted by marking them,
//! [`encryption`] those of models with encrypted fields, [`reseal`] those of moving their
//! stored values to the current keys, [`in_place`] those of a field converted where it is
//! stored, and [`timeouts`] those of the limits a transaction is opened with.

pub mod encryption;
pub mod in_place;
pub mod inheritance;
pub mod raw;
pub mod relations;
pub mod reseal;
pub mod soft_delete;
pub mod timeouts;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use chrono::{DateTime, NaiveDate, Utc};
use fundamental_core::Error as _;
use fundamental_db::{
    KeyedRepositoryTransaction, RepositoryTransaction, Transaction, TransactionOptions,
    Transactional,
};
use fundamental_macros::{Attribute, Entity};
use fundamental_typeql::{Query, Snapshot, TransactionKind, TypeqlError, TypeqlPool, TypeqlResult};
use tokio::sync::Barrier;
use uuid::Uuid;

mod queries;
pub use queries::*;

/// An address, as an attribute type any entity may own.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
#[attribute(regex = "^.+@.+$")]
pub struct Email(pub String);

/// Where a person's profile stands.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
#[attribute(values("draft", "live"))]
pub struct Stage(pub String);

/// A model with a field of every shape.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Person {
    #[entity(id)]
    pub id: Uuid,
    pub name: String,
    pub nickname: Option<String>,
    pub tags: BTreeSet<String>,
    #[entity(unique)]
    pub email: Email,
    #[entity(range(min = 0, max = 150))]
    pub age: Option<u8>,
    pub stage: Stage,
    pub active: bool,
    pub ratio: f64,
    pub born: Option<NaiveDate>,
    pub seen_at: Option<DateTime<Utc>>,
}

/// A person with every field set.
pub fn ada() -> Person {
    Person {
        id: Uuid::new_v4(),
        name: "Ada".to_owned(),
        nickname: Some("the countess".to_owned()),
        tags: BTreeSet::from(["engine".to_owned(), "notes".to_owned()]),
        email: Email("ada@example.com".to_owned()),
        age: Some(36),
        stage: Stage("live".to_owned()),
        active: true,
        ratio: 0.5,
        born: NaiveDate::from_ymd_opt(1815, 12, 10),
        seen_at: DateTime::from_timestamp(1_700_000_000, 0),
    }
}

/// A person with nothing optional, under an address of their own.
pub fn plain(name: &str) -> Person {
    Person {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        nickname: None,
        tags: BTreeSet::new(),
        email: Email(format!("{}@example.com", name.to_lowercase())),
        age: None,
        stage: Stage("draft".to_owned()),
        active: false,
        ratio: 0.0,
        born: None,
        seen_at: None,
    }
}

/// A pool whose database knows what a person is.
async fn defined(pool: &TypeqlPool) {
    pool.define::<Person>()
        .await
        .expect("the schema is defined");
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! entity_cases {
    ($with_pool:path) => {
        $crate::support::entity_cases! {
            @each $with_pool;
            an_entity_round_trips_with_a_field_of_every_shape,
            an_entity_with_nothing_optional_round_trips,
            a_missing_entity_is_none,
            a_taken_key_is_a_unique_violation,
            a_taken_unique_value_is_a_unique_violation,
            a_value_that_breaks_its_regex_is_a_value_constraint,
            a_value_outside_its_range_is_a_value_constraint,
            a_value_not_among_the_allowed_is_a_value_constraint,
            an_entity_with_no_key_is_refused_at_commit_as_a_cardinality,
            an_update_replaces_what_the_entity_owns,
            updating_an_entity_that_is_not_stored_is_not_found,
            a_delete_removes_the_entity_and_says_whether_one_was_there,
            all_and_count_see_every_entity,
            insert_many_stores_all_or_none,
            a_rolled_back_transaction_leaves_nothing,
            a_committed_transaction_keeps_everything_it_wrote,
            of_two_conflicting_transactions_one_is_refused_as_retryable,
            a_conflicting_transaction_is_run_again_until_it_commits,
            values_are_bound_and_never_become_query_text,
            defining_a_model_twice_changes_nothing,
            the_generic_transaction_traits_store_an_entity,
            the_generic_transaction_traits_read_and_delete_an_entity,
            the_health_check_answers_on_a_live_database,
            every_read_of_a_pool_ends_without_a_refusal,
            a_transaction_dropped_before_its_end_writes_nothing,
            a_typed_query_compares_numbers_and_text,
            a_typed_query_compares_flags_ids_dates_and_shared_attributes,
            a_typed_query_combines_conditions_with_and_or_and_not,
            a_typed_query_asks_whether_an_optional_or_a_set_field_holds_a_value,
            a_typed_query_searches_text_by_part_prefix_and_regex,
            a_typed_query_sorts_its_answers,
            a_typed_query_pages_its_answers,
            a_typed_query_reads_whole_entities,
            a_typed_query_with_no_answer_is_empty,
            a_typed_query_of_nothing_counts_zero_and_reduces_to_none,
            a_typed_query_binds_values_with_quotes_dollars_and_newlines,
            a_typed_query_counts_and_sums,
            a_typed_query_reduces_to_the_least_the_greatest_and_the_middle,
            a_typed_query_groups_its_answers,
            a_typed_query_keeps_the_groups_a_having_admits,
            a_typed_query_filters_by_what_a_relation_leads_to,
            a_typed_query_through_a_relation_counts_and_pages_each_entity_once,
            a_typed_query_joins_what_a_relation_leads_to_into_tuples,
            a_typed_query_reduces_and_filters_what_it_joined,
            a_typed_query_inside_a_transaction_sees_what_it_wrote,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::$case).await;
            }
        )*
    };
}
pub(crate) use entity_cases;

pub async fn an_entity_round_trips_with_a_field_of_every_shape(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();

    people.insert(&ada).await.expect("stored");

    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada.clone()));
    assert!(people.exists(&ada.id).await.expect("asked"));
}

pub async fn an_entity_with_nothing_optional_round_trips(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let bob = plain("Bob");

    people.insert(&bob).await.expect("stored");

    assert_eq!(people.find(&bob.id).await.expect("read"), Some(bob));
}

pub async fn a_missing_entity_is_none(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    people.insert(&ada()).await.expect("stored");
    let nobody = Uuid::new_v4();

    assert_eq!(people.find(&nobody).await.expect("read"), None);
    assert!(!people.exists(&nobody).await.expect("asked"));
}

pub async fn a_taken_key_is_a_unique_violation(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();
    people.insert(&ada).await.expect("stored");
    let mut twin = plain("Twin");
    twin.id = ada.id;

    let refused = people.insert(&twin).await.expect_err("the key is taken");

    assert!(
        matches!(refused, TypeqlError::UniqueViolation { .. }),
        "{refused:?}"
    );
    assert!(!refused.is_retryable());
    assert_eq!(people.count().await.expect("counted"), 1);
}

pub async fn a_taken_unique_value_is_a_unique_violation(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();
    people.insert(&ada).await.expect("stored");
    let mut impostor = plain("Impostor");
    impostor.email = ada.email.clone();

    let refused = people
        .insert(&impostor)
        .await
        .expect_err("the address is taken");

    assert!(
        matches!(refused, TypeqlError::UniqueViolation { .. }),
        "{refused:?}"
    );
    assert_eq!(people.find(&impostor.id).await.expect("read"), None);
}

pub async fn a_value_that_breaks_its_regex_is_a_value_constraint(pool: TypeqlPool) {
    defined(&pool).await;
    let mut person = plain("Cy");
    person.email = Email("no address at all".to_owned());

    refused_as_a_value_constraint(&pool, &person).await;
}

pub async fn a_value_outside_its_range_is_a_value_constraint(pool: TypeqlPool) {
    defined(&pool).await;
    let mut person = plain("Di");
    person.age = Some(200);

    refused_as_a_value_constraint(&pool, &person).await;
}

pub async fn a_value_not_among_the_allowed_is_a_value_constraint(pool: TypeqlPool) {
    defined(&pool).await;
    let mut person = plain("Ed");
    person.stage = Stage("retired".to_owned());

    refused_as_a_value_constraint(&pool, &person).await;
}

/// `person` is refused for one of its values, and nothing of it is stored.
async fn refused_as_a_value_constraint(pool: &TypeqlPool, person: &Person) {
    let people = pool.repository::<Person>();

    let refused = people
        .insert(person)
        .await
        .expect_err("the value is refused");

    assert!(
        matches!(refused, TypeqlError::ValueConstraint { .. }),
        "{refused:?}"
    );
    assert!(!refused.is_retryable());
    assert_eq!(people.count().await.expect("counted"), 0);
}

pub async fn an_entity_with_no_key_is_refused_at_commit_as_a_cardinality(pool: TypeqlPool) {
    defined(&pool).await;
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    tx.query(&Query::new("insert $p isa person;"))
        .await
        .expect("counted only at commit");

    let refused = tx.commit().await.expect_err("a person owns a key");

    assert!(
        matches!(refused, TypeqlError::Cardinality { .. }),
        "{refused:?}"
    );
    assert_eq!(
        pool.repository::<Person>().count().await.expect("counted"),
        0
    );
}

pub async fn an_update_replaces_what_the_entity_owns(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let mut ada = ada();
    people.insert(&ada).await.expect("stored");
    let bystander = plain("Bystander");
    people.insert(&bystander).await.expect("stored");

    ada.name = "Ada Lovelace".to_owned();
    ada.nickname = None;
    ada.tags = BTreeSet::from(["notes".to_owned(), "poetry".to_owned()]);
    ada.age = Some(37);
    ada.stage = Stage("draft".to_owned());
    ada.born = None;
    people.update(&ada).await.expect("updated");

    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada));
    assert_eq!(
        people.find(&bystander.id).await.expect("read"),
        Some(bystander),
        "only the entity of that key changes"
    );
}

pub async fn updating_an_entity_that_is_not_stored_is_not_found(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();

    let refused = people.update(&ada()).await.expect_err("nobody to update");

    assert!(
        matches!(refused, TypeqlError::NotFound { .. }),
        "{refused:?}"
    );
    assert_eq!(people.count().await.expect("counted"), 0);
}

pub async fn a_delete_removes_the_entity_and_says_whether_one_was_there(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();
    let bob = plain("Bob");
    people
        .insert_many(&[ada.clone(), bob.clone()])
        .await
        .expect("stored");

    assert!(people.delete(&ada.id).await.expect("deleted"));
    assert!(!people.delete(&ada.id).await.expect("asked again"));

    assert_eq!(people.find(&ada.id).await.expect("read"), None);
    assert_eq!(people.find(&bob.id).await.expect("read"), Some(bob));
}

pub async fn all_and_count_see_every_entity(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    assert_eq!(people.all().await.expect("listed"), []);
    assert_eq!(people.count().await.expect("counted"), 0);
    let mut stored = vec![ada(), plain("Bob"), plain("Cy")];
    people.insert_many(&stored).await.expect("stored");

    let mut listed = people.all().await.expect("listed");

    listed.sort_by_key(|person| person.id);
    stored.sort_by_key(|person| person.id);
    assert_eq!(listed, stored);
    assert_eq!(people.count().await.expect("counted"), 3);
}

pub async fn insert_many_stores_all_or_none(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let bob = plain("Bob");
    let mut twin = plain("Twin");
    twin.id = bob.id;

    let refused = people
        .insert_many(&[plain("Ann"), bob, twin])
        .await
        .expect_err("the third repeats the second's key");

    assert!(
        matches!(refused, TypeqlError::UniqueViolation { .. }),
        "{refused:?}"
    );
    assert_eq!(people.count().await.expect("counted"), 0);
}

pub async fn a_rolled_back_transaction_leaves_nothing(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    let within = tx.repository::<Person>();
    within.insert(&ada).await.expect("written");
    assert_eq!(
        within.find(&ada.id).await.expect("read"),
        Some(ada.clone()),
        "a transaction reads its own writes"
    );
    assert_eq!(
        pool.repository::<Person>()
            .find(&ada.id)
            .await
            .expect("read"),
        None,
        "nobody else does before it commits"
    );

    tx.rollback().await.expect("rolled back");

    assert_eq!(
        pool.repository::<Person>().count().await.expect("counted"),
        0
    );
}

pub async fn a_committed_transaction_keeps_everything_it_wrote(pool: TypeqlPool) {
    defined(&pool).await;
    let (ada, bob) = (ada(), plain("Bob"));

    let stored = pool
        .transaction(async |tx| {
            let people = tx.repository::<Person>();
            people.insert(&ada).await?;
            people.insert(&bob).await?;
            people.count().await
        })
        .await;

    assert_eq!(stored.expect("committed"), 2);
    assert_eq!(
        pool.repository::<Person>().count().await.expect("counted"),
        2
    );
}

pub async fn of_two_conflicting_transactions_one_is_refused_as_retryable(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    pool.repository::<Person>()
        .insert(&ada)
        .await
        .expect("stored");
    let first = pool.begin(TransactionKind::Write).await.expect("begun");
    let second = pool.begin(TransactionKind::Write).await.expect("begun");
    let (mut one, mut two) = (ada.clone(), ada.clone());
    one.name = "Ada the first".to_owned();
    two.name = "Ada the second".to_owned();
    first
        .repository::<Person>()
        .update(&one)
        .await
        .expect("written");
    second
        .repository::<Person>()
        .update(&two)
        .await
        .expect("written");

    first.commit().await.expect("the first to commit wins");
    let refused = second.commit().await.expect_err("the second conflicts");

    assert!(
        matches!(refused, TypeqlError::Conflict { .. }),
        "{refused:?}"
    );
    assert!(refused.is_retryable());
    assert_eq!(
        pool.repository::<Person>()
            .find(&ada.id)
            .await
            .expect("read"),
        Some(one)
    );
}

/// What two racing transactions share.
#[derive(Clone)]
struct Race {
    /// Passed once both first runs have written, so exactly one of them conflicts.
    both_wrote: Arc<Barrier>,
    /// How many times the work ran, over both.
    runs: Arc<AtomicU32>,
}

/// Stores `renamed` in a transaction that, on its first run, commits only once the other
/// has written too.
async fn rename_in_a_race(pool: TypeqlPool, renamed: Person, race: Race) -> TypeqlResult<()> {
    let first_run = Arc::new(AtomicBool::new(true));
    pool.transaction(async move |tx| {
        race.runs.fetch_add(1, Ordering::SeqCst);
        tx.repository::<Person>().update(&renamed).await?;
        if first_run.swap(false, Ordering::SeqCst) {
            race.both_wrote.wait().await;
        }
        Ok(())
    })
    .await
}

pub async fn a_conflicting_transaction_is_run_again_until_it_commits(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    pool.repository::<Person>()
        .insert(&ada)
        .await
        .expect("stored");
    let race = Race {
        both_wrote: Arc::new(Barrier::new(2)),
        runs: Arc::new(AtomicU32::new(0)),
    };
    let rename = |name: &str| {
        let mut renamed = ada.clone();
        renamed.name = name.to_owned();
        tokio::spawn(rename_in_a_race(pool.clone(), renamed, race.clone()))
    };
    let (one, two) = (rename("Ada the first"), rename("Ada the second"));

    let outcomes = [one.await.expect("joined"), two.await.expect("joined")];

    for outcome in outcomes {
        outcome.expect("committed, one of them on its second run");
    }
    let runs = race.runs;

    assert_eq!(runs.load(Ordering::SeqCst), 3, "one of the two ran twice");
    let stored = pool
        .repository::<Person>()
        .find(&ada.id)
        .await
        .expect("read");
    let name = stored.expect("still stored").name;
    assert!(
        name == "Ada the first" || name == "Ada the second",
        "{name}"
    );
}

pub async fn values_are_bound_and_never_become_query_text(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let bystander = plain("Bystander");
    people.insert(&bystander).await.expect("stored");
    let hostile = "it's \"quoted\"; $x isa person; delete $e;\nline two \\ and a tab\t.";
    let mut person = plain("Hostile");
    person.name = hostile.to_owned();
    person.nickname = Some("'; match $p isa person; delete $p; '".to_owned());
    person.tags = BTreeSet::from(["\"".to_owned(), "$tag".to_owned(), "a\nb".to_owned()]);

    people.insert(&person).await.expect("stored as written");

    assert_eq!(
        people.find(&person.id).await.expect("read"),
        Some(person.clone())
    );
    assert_eq!(people.count().await.expect("counted"), 2);
    person.name = format!("{hostile}{hostile}");
    people.update(&person).await.expect("updated as written");
    assert_eq!(people.find(&person.id).await.expect("read"), Some(person));
    assert_eq!(
        people.find(&bystander.id).await.expect("read"),
        Some(bystander)
    );
}

pub async fn defining_a_model_twice_changes_nothing(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();
    people.insert(&ada).await.expect("stored");

    pool.define::<Person>().await.expect("defined again");

    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada));
}

pub async fn the_generic_transaction_traits_store_an_entity(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    let mut tx = Transactional::begin(&pool, Snapshot).await.expect("begun");

    let stored = RepositoryTransaction::insert(&mut tx, &ada).await;
    assert_eq!(stored.expect("stored"), ada);
    let again: Option<Person> = tx.insert_if_absent(&ada).await.expect("asked");
    assert_eq!(again, None, "already there");
    let mut renamed = ada.clone();
    renamed.name = "Ada Lovelace".to_owned();
    let upserted = tx.upsert(&renamed).await;
    assert_eq!(upserted.expect("upserted"), renamed);
    Transaction::commit(tx).await.expect("committed");

    let people = pool.repository::<Person>();
    assert_eq!(people.find(&ada.id).await.expect("read"), Some(renamed));
}

pub async fn the_generic_transaction_traits_read_and_delete_an_entity(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();
    let people = pool.repository::<Person>();
    people.insert(&ada).await.expect("stored");
    let mut tx = Transactional::begin(&pool, Snapshot).await.expect("begun");

    let found: Option<Person> = tx.find(&ada.id).await.expect("read");
    assert_eq!(found, Some(ada.clone()));
    let missing: Result<Person, _> = tx.find_required(&Uuid::new_v4()).await;
    assert_eq!(missing.expect_err("nobody").http_status_code(), 404);
    let deleted = KeyedRepositoryTransaction::<Person, _>::delete(&mut tx, &ada.id).await;
    assert!(deleted.expect("deleted"));
    Transaction::rollback(tx).await.expect("rolled back");

    let kept = people.exists(&ada.id).await.expect("asked");
    assert!(kept, "the delete was rolled back");
}

/// Every way a pool reads on its own, each in a read transaction that is then closed: a
/// repository's reads, a typed query, a written query, and a read transaction ended by hand.
///
/// A binary also runs it under a log capture, to hold that none of them is refused.
pub async fn every_read_of_a_pool_ends_without_a_refusal(pool: TypeqlPool) {
    defined(&pool).await;
    let people = pool.repository::<Person>();
    let ada = ada();
    people.insert(&ada).await.expect("stored");

    assert!(people.exists(&ada.id).await.expect("asked"));
    assert_eq!(people.count().await.expect("counted"), 1);
    let named = people.query().filter(|p| p.name.eq("Ada")).all().await;
    assert_eq!(named.expect("queried").len(), 1);
    assert_eq!(people.find(&ada.id).await.expect("read"), Some(ada));
    a_read_transaction_is_ended_by_hand(&pool).await;
}

/// A written query on the pool, then one in a read transaction ended through each interface.
async fn a_read_transaction_is_ended_by_hand(pool: &TypeqlPool) {
    let written = Query::new("match $p isa person; reduce $c = count;");
    pool.query(&written).await.expect("answered");

    let tx = pool.begin(TransactionKind::Read).await.expect("begun");
    tx.query(&written).await.expect("answered");
    tx.rollback()
        .await
        .expect("a read transaction is closed, not refused");
    let generic = pool
        .begin_with(TransactionOptions::new(Snapshot).read_only())
        .await
        .expect("begun");
    Transaction::rollback(generic).await.expect("closed");
}

/// What the captured log `lines` of [`every_read_of_a_pool_ends_without_a_refusal`] must not
/// hold: a warning or an error of this crate, or an operation the engine refused.
pub fn no_read_was_refused(lines: &[&str]) -> Result<(), String> {
    let refused = lines.iter().find(|line| {
        let loud = line.contains(" WARN ") || line.contains(" ERROR ");
        (loud && line.contains("fundamental_typeql"))
            || line.contains("TypeDB refused the operation")
            || line.contains("TSV3")
    });
    refused.map_or(Ok(()), |line| Err(format!("a read logged: {line}")))
}

pub async fn a_transaction_dropped_before_its_end_writes_nothing(pool: TypeqlPool) {
    defined(&pool).await;
    let ada = ada();

    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    tx.repository::<Person>()
        .insert(&ada)
        .await
        .expect("written");
    drop(tx);

    defined(&pool).await;
    let people = pool.repository::<Person>();
    assert!(!people.exists(&ada.id).await.expect("asked"));
    people
        .insert(&ada)
        .await
        .expect("the dropped transaction holds nothing back");
}

pub async fn the_health_check_answers_on_a_live_database(pool: TypeqlPool) {
    pool.health_check().await.expect("reachable");
    pool.ping().await.expect("reachable");
}
