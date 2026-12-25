//! The steps of a generated sequence, and how one is run on a pool.

use fundamental_typeql::{Query, TransactionKind, TypeqlPool, TypeqlTransaction};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::{Just, Strategy, any, prop_oneof};
use proptest::sample::select;

use super::filter::{Filter, filter};
use super::model::{Person, id, person};
use crate::scripts::shown::{refusal, shown};

/// One step of a sequence: something an application does through the framework.
#[derive(Debug, Clone)]
pub enum Op {
    Insert(Person),
    InsertMany(Vec<Person>),
    Update(Person),
    Delete(String),
    Find(String),
    Everyone,
    Select {
        filter: Option<Filter>,
        order: Order,
        limit: Option<u64>,
        offset: u64,
    },
    Reduce(Option<Filter>, Reduction),
    /// Two write transactions open at once, each updating a person, committed in turn.
    Race(Person, Person),
    /// Several steps in one transaction, then committed or rolled back.
    Unit(Vec<Within>, bool),
    /// A person inserted with no key, refused when the transaction commits.
    Keyless,
}

/// A step inside one transaction.
#[derive(Debug, Clone)]
pub enum Within {
    Insert(Person),
    Update(Person),
    Delete(String),
    Find(String),
    Count,
}

/// What a typed query's answers are ordered by, before the id.
#[derive(Debug, Clone, Copy)]
pub enum Order {
    NameUp,
    NameDown,
    AgeUp,
    AgeDown,
    NicknameUp,
    RatioDown,
}

/// What a typed query reduces its answers to.
#[derive(Debug, Clone, Copy)]
pub enum Reduction {
    Count,
    SumAge,
    MinAge,
    MaxAge,
    MeanAge,
    MedianRatio,
    SumRatio,
    MinName,
    CountByStage,
    MaxAgeByNickname,
}

fn within() -> impl Strategy<Value = Within> {
    prop_oneof![
        3 => person().prop_map(Within::Insert),
        2 => person().prop_map(Within::Update),
        1 => id().prop_map(Within::Delete),
        1 => id().prop_map(Within::Find),
        1 => Just(Within::Count),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    let order = select(vec![
        Order::NameUp,
        Order::NameDown,
        Order::AgeUp,
        Order::AgeDown,
        Order::NicknameUp,
        Order::RatioDown,
    ]);
    let reduction = select(vec![
        Reduction::Count,
        Reduction::SumAge,
        Reduction::MinAge,
        Reduction::MaxAge,
        Reduction::MeanAge,
        Reduction::MedianRatio,
        Reduction::SumRatio,
        Reduction::MinName,
        Reduction::CountByStage,
        Reduction::MaxAgeByNickname,
    ]);
    let select = (option::of(filter()), order, option::of(0..4_u64), 0..3_u64).prop_map(
        |(filter, order, limit, offset)| Op::Select {
            filter,
            order,
            limit,
            offset,
        },
    );
    prop_oneof![
        8 => person().prop_map(Op::Insert),
        2 => vec(person(), 0..4).prop_map(Op::InsertMany),
        4 => person().prop_map(Op::Update),
        2 => id().prop_map(Op::Delete),
        2 => id().prop_map(Op::Find),
        1 => Just(Op::Everyone),
        6 => select,
        4 => (option::of(filter()), reduction).prop_map(|(filter, reduction)| Op::Reduce(filter, reduction)),
        2 => (person(), person()).prop_map(|(first, second)| Op::Race(first, second)),
        2 => (vec(within(), 1..5), any::<bool>()).prop_map(|(steps, commit)| Op::Unit(steps, commit)),
        1 => Just(Op::Keyless),
    ]
}

/// A sequence of `len` steps.
pub fn ops(len: usize) -> impl Strategy<Value = Vec<Op>> {
    vec(op(), len)
}

/// Runs `sequence` on `pool`'s empty database. The outcomes are those of defining the model,
/// of each step in turn, and last what is stored and the schema's text.
pub async fn play(pool: &TypeqlPool, sequence: &[Op]) -> Vec<String> {
    let mut outcomes = vec![shown(&pool.define::<Person>().await)];
    for op in sequence {
        outcomes.push(run(pool, op).await);
    }
    outcomes.push(everyone(pool).await);
    outcomes.push(shown(&pool.schema().await));
    outcomes
}

async fn run(pool: &TypeqlPool, op: &Op) -> String {
    let people = pool.repository::<Person>();
    match op {
        Op::Insert(person) => shown(&people.insert(person).await),
        Op::InsertMany(several) => shown(&people.insert_many(several).await),
        Op::Update(person) => shown(&people.update(person).await),
        Op::Delete(id) => shown(&people.delete(id).await),
        Op::Find(id) => shown(&people.find(id).await),
        Op::Everyone => everyone(pool).await,
        Op::Select {
            filter,
            order,
            limit,
            offset,
        } => select_people(pool, filter.as_ref(), *order, *limit, *offset).await,
        Op::Reduce(filter, reduction) => reduce(pool, filter.as_ref(), *reduction).await,
        Op::Race(first, second) => race(pool, first, second).await,
        Op::Unit(steps, commit) => unit(pool, steps, *commit).await,
        Op::Keyless => keyless(pool).await,
    }
}

/// Everyone stored, by id, and how many they are.
async fn everyone(pool: &TypeqlPool) -> String {
    let people = pool.repository::<Person>();
    let all = people.all().await.map(|mut all| {
        all.sort_by(|left, right| left.id.cmp(&right.id));
        all
    });
    format!("{}\n{}", shown(&all), shown(&people.count().await))
}

async fn select_people(
    pool: &TypeqlPool,
    filter: Option<&Filter>,
    order: Order,
    limit: Option<u64>,
    offset: u64,
) -> String {
    let mut query = pool.repository::<Person>().query();
    if let Some(filter) = filter {
        query = query.filter(|p| filter.predicate(p));
    }
    query = match order {
        Order::NameUp => query.sort_by(|p| p.name.asc()),
        Order::NameDown => query.sort_by(|p| p.name.desc()),
        Order::AgeUp => query.sort_by(|p| p.age.asc()),
        Order::AgeDown => query.sort_by(|p| p.age.desc()),
        Order::NicknameUp => query.sort_by(|p| p.nickname.asc()),
        Order::RatioDown => query.sort_by(|p| p.ratio.desc()),
    };
    query = query.sort_by(|p| p.id.asc()).offset(offset);
    if let Some(limit) = limit {
        query = query.limit(limit);
    }
    format!(
        "{}\n{}",
        shown(&query.all().await),
        shown(&query.first().await)
    )
}

async fn reduce(pool: &TypeqlPool, filter: Option<&Filter>, reduction: Reduction) -> String {
    let mut query = pool.repository::<Person>().query();
    if let Some(filter) = filter {
        query = query.filter(|p| filter.predicate(p));
    }
    match reduction {
        Reduction::Count => shown(&query.count().await),
        Reduction::SumAge => shown(&query.aggregate(|p| p.age.sum()).await),
        Reduction::MinAge => shown(&query.aggregate(|p| p.age.min()).await),
        Reduction::MaxAge => shown(&query.aggregate(|p| p.age.max()).await),
        Reduction::MeanAge => shown(&query.aggregate(|p| p.age.mean()).await),
        Reduction::MedianRatio => shown(&query.aggregate(|p| p.ratio.median()).await),
        Reduction::SumRatio => shown(&query.aggregate(|p| p.ratio.sum()).await),
        Reduction::MinName => shown(&query.aggregate(|p| p.name.min()).await),
        Reduction::CountByStage => shown(&query.group_by(|p| &p.stage).count().all().await),
        Reduction::MaxAgeByNickname => {
            let groups = query.group_by(|p| &p.nickname).aggregate(|p| p.age.max());
            shown(&groups.all().await)
        }
    }
}

async fn race(pool: &TypeqlPool, first: &Person, second: &Person) -> String {
    let (one, two) = match (
        pool.begin(TransactionKind::Write).await,
        pool.begin(TransactionKind::Write).await,
    ) {
        (Ok(one), Ok(two)) => (one, two),
        (Err(error), _) | (_, Err(error)) => return refusal(&error),
    };
    let wrote_one = shown(&one.repository::<Person>().update(first).await);
    let wrote_two = shown(&two.repository::<Person>().update(second).await);
    let committed_one = shown(&one.commit().await);
    let committed_two = shown(&two.commit().await);
    [wrote_one, wrote_two, committed_one, committed_two].join("\n")
}

async fn unit(pool: &TypeqlPool, steps: &[Within], commit: bool) -> String {
    let tx = match pool.begin(TransactionKind::Write).await {
        Ok(tx) => tx,
        Err(error) => return refusal(&error),
    };
    let mut outcomes = Vec::with_capacity(steps.len() + 1);
    for step in steps {
        outcomes.push(within_transaction(&tx, step).await);
    }
    outcomes.push(if commit {
        shown(&tx.commit().await)
    } else {
        shown(&tx.rollback().await)
    });
    outcomes.join("\n")
}

async fn within_transaction(tx: &TypeqlTransaction, step: &Within) -> String {
    let people = tx.repository::<Person>();
    match step {
        Within::Insert(person) => shown(&people.insert(person).await),
        Within::Update(person) => shown(&people.update(person).await),
        Within::Delete(id) => shown(&people.delete(id).await),
        Within::Find(id) => shown(&people.find(id).await),
        Within::Count => shown(&people.count().await),
    }
}

async fn keyless(pool: &TypeqlPool) -> String {
    let tx = match pool.begin(TransactionKind::Write).await {
        Ok(tx) => tx,
        Err(error) => return refusal(&error),
    };
    let inserted = tx.query(&Query::new("insert $p isa person;")).await;
    format!(
        "{}\n{}",
        shown(&inserted.map(|answer| answer.into_rows().len())),
        shown(&tx.commit().await)
    )
}
