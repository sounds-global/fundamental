//! [`Predicate`]: a condition on the instances a query matches.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::{BitAnd, BitOr, Not};

use super::{Comparator, Subject, Var};
use crate::model::typeql::Value;

/// A condition a query's filter states, built from a model's field handles.
///
/// Conditions combine with `&` (both hold), `|` (either holds, TypeQL's `or`) and `!` (it does
/// not hold, TypeQL's `not`):
///
/// ```
/// use fundamental_core::model::typeql::query::{Field, OptionalField, Predicate, Var};
///
/// let age: Field<u8> = Field::new(Var::slot(0), "person-age");
/// let nickname: OptionalField<String> = OptionalField::new(Var::slot(0), "person-nickname");
///
/// let wanted: Predicate = age.gte(18) & (nickname.is_none() | !nickname.eq("Bob"));
/// assert!(matches!(wanted, Predicate::All(both) if both.len() == 2));
/// ```
///
/// Every value in it travels beside the query's text, bound to a variable. The one exception is
/// the regex of [`Like`](Self::Like), which TypeDB takes as a literal only and which is therefore
/// a `&'static str`.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum Predicate {
    /// `subject` compares to `value` as `comparator` says.
    Compare {
        /// What is compared.
        subject: Subject,
        /// How.
        comparator: Comparator,
        /// The value it is compared with, bound to the query.
        value: Value,
    },
    /// `owner` owns an `attribute` matching the regex `pattern`.
    Like {
        /// The instance that owns the attribute.
        owner: Var,
        /// The label of the attribute type.
        attribute: &'static str,
        /// The regex, written into the query as a string literal.
        pattern: &'static str,
    },
    /// `owner` owns an `attribute` that starts with `prefix`, byte for byte.
    Prefix {
        /// The instance that owns the attribute.
        owner: Var,
        /// The label of the attribute type.
        attribute: &'static str,
        /// What the value starts with, bound to the query.
        prefix: String,
    },
    /// `owner` owns at least one `attribute`.
    Owns {
        /// The instance that owns the attribute.
        owner: Var,
        /// The label of the attribute type.
        attribute: &'static str,
    },
    /// An instance `var` is linked as its last hop says, and `body` holds for it.
    Exists {
        /// The instance reached.
        var: Var,
        /// What holds for it, if anything more than being there.
        body: Option<Box<Self>>,
    },
    /// Every one holds.
    All(Vec<Self>),
    /// At least one holds.
    Any(Vec<Self>),
    /// It does not hold.
    Not(Box<Self>),
}

impl BitAnd for Predicate {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        match (self, other) {
            (Self::All(mut both), Self::All(more)) => {
                both.extend(more);
                Self::All(both)
            }
            (Self::All(mut both), other) => {
                both.push(other);
                Self::All(both)
            }
            (first, Self::All(mut both)) => {
                both.insert(0, first);
                Self::All(both)
            }
            (first, other) => Self::All(vec![first, other]),
        }
    }
}

impl BitOr for Predicate {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        match (self, other) {
            (Self::Any(mut either), Self::Any(more)) => {
                either.extend(more);
                Self::Any(either)
            }
            (Self::Any(mut either), other) => {
                either.push(other);
                Self::Any(either)
            }
            (first, Self::Any(mut either)) => {
                either.insert(0, first);
                Self::Any(either)
            }
            (first, other) => Self::Any(vec![first, other]),
        }
    }
}

impl Not for Predicate {
    type Output = Self;

    fn not(self) -> Self {
        Self::Not(Box::new(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owns(attribute: &'static str) -> Predicate {
        Predicate::Owns {
            owner: Var::slot(0),
            attribute,
        }
    }

    #[test]
    fn and_gathers_every_condition_in_one_list() {
        let all = owns("a") & owns("b") & owns("c");
        assert_eq!(all, Predicate::All(vec![owns("a"), owns("b"), owns("c")]));
    }

    #[test]
    fn or_gathers_every_branch_in_one_list() {
        let any = owns("a") | owns("b") | owns("c");
        assert_eq!(any, Predicate::Any(vec![owns("a"), owns("b"), owns("c")]));
    }

    #[test]
    fn and_binds_tighter_than_or_as_the_operators_do() {
        let mixed = owns("a") | owns("b") & owns("c");
        assert_eq!(
            mixed,
            Predicate::Any(vec![owns("a"), Predicate::All(vec![owns("b"), owns("c")])])
        );
    }

    #[test]
    fn a_list_on_the_right_is_joined_too() {
        let any = owns("a") | (owns("b") | owns("c"));
        assert_eq!(any, Predicate::Any(vec![owns("a"), owns("b"), owns("c")]));
        let all = owns("a") & (owns("b") & owns("c"));
        assert_eq!(all, Predicate::All(vec![owns("a"), owns("b"), owns("c")]));
    }

    #[test]
    fn not_wraps_the_condition_it_denies() {
        assert_eq!(!owns("a"), Predicate::Not(Box::new(owns("a"))));
    }
}
