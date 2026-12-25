//! The conditions a generated typed query filters by.

use fundamental_core::model::typeql::query::{Predicate, Queryable};
use proptest::prelude::{Just, Strategy, prop_oneof};
use proptest::sample::select;

use super::model::{Person, Stage};

/// A condition on a person's fields.
#[derive(Debug, Clone)]
pub enum Filter {
    AgeAtLeast(u8),
    AgeBelow(u8),
    NameContains(&'static str),
    NameStarts(&'static str),
    Nicknamed,
    Tagged(&'static str),
    Untagged,
    Staged(&'static str),
    RatioAbove(f64),
    Not(Box<Self>),
    Both(Box<Self>, Box<Self>),
    Either(Box<Self>, Box<Self>),
}

impl Filter {
    /// This condition, as the typed query builder writes it.
    pub fn predicate(&self, p: &<Person as Queryable>::Fields) -> Predicate {
        match self {
            Self::AgeAtLeast(age) => p.age.gte(*age),
            Self::AgeBelow(age) => p.age.lt(*age),
            Self::NameContains(part) => p.name.contains(*part),
            Self::NameStarts(prefix) => p.name.starts_with(*prefix),
            Self::Nicknamed => p.nickname.is_some(),
            Self::Tagged(tag) => p.tags.contains(*tag),
            Self::Untagged => p.tags.is_empty(),
            Self::Staged(stage) => p.stage.eq(Stage((*stage).to_owned())),
            Self::RatioAbove(ratio) => p.ratio.gt(*ratio),
            Self::Not(inner) => !inner.predicate(p),
            Self::Both(left, right) => left.predicate(p) & right.predicate(p),
            Self::Either(left, right) => left.predicate(p) | right.predicate(p),
        }
    }
}

fn leaf() -> impl Strategy<Value = Filter> {
    prop_oneof![
        select(vec![0_u8, 18, 36, 150]).prop_map(Filter::AgeAtLeast),
        select(vec![18_u8, 65]).prop_map(Filter::AgeBelow),
        select(vec!["a", "AR", "\"q\"; $x"]).prop_map(Filter::NameContains),
        select(vec!["A", "it's", ""]).prop_map(Filter::NameStarts),
        Just(Filter::Nicknamed),
        select(vec!["x", "notes"]).prop_map(Filter::Tagged),
        Just(Filter::Untagged),
        select(vec!["draft", "live"]).prop_map(Filter::Staged),
        select(vec![0.0, 0.25]).prop_map(Filter::RatioAbove),
    ]
}

/// A condition, or two combined, or one negated.
pub fn filter() -> impl Strategy<Value = Filter> {
    prop_oneof![
        4 => leaf(),
        1 => leaf().prop_map(|inner| Filter::Not(Box::new(inner))),
        1 => (leaf(), leaf()).prop_map(|(left, right)| Filter::Both(Box::new(left), Box::new(right))),
        1 => (leaf(), leaf()).prop_map(|(left, right)| Filter::Either(Box::new(left), Box::new(right))),
    ]
}
