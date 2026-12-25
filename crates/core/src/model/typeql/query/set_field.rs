//! [`SetField`]: the handle on a `BTreeSet` field of a model.

use core::marker::PhantomData;

use super::single_valued::{compare, owns};
use super::{Comparator, Operand, Predicate, Var};
use crate::model::typeql::OwnedField;

/// The handle on a field that holds any number of `T`s.
///
/// ```
/// use fundamental_core::model::typeql::query::{SetField, Var};
///
/// let tags: SetField<String> = SetField::new(Var::slot(0), "person-tags");
/// let untagged_or_urgent = tags.is_empty() | tags.contains("urgent");
/// # let _ = untagged_or_urgent;
/// ```
#[derive(Debug)]
pub struct SetField<T> {
    owner: Var,
    attribute: &'static str,
    /// `fn() -> T`, so the member type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> T>,
}

// Unbounded, so that a model's field of a type TypeDB cannot hold is refused once, where the
// model is declared, and not again by its handle.
impl<T> SetField<T> {
    /// The handle on the `attribute` that `owner` owns.
    #[must_use]
    pub const fn new(owner: Var, attribute: &'static str) -> Self {
        Self {
            owner,
            attribute,
            holds: PhantomData,
        }
    }
}

impl<T: OwnedField> SetField<T> {
    /// `member` is in the set.
    pub fn contains(&self, member: impl Operand<T>) -> Predicate {
        compare::<T>(&self.owner, self.attribute, Comparator::Eq, member)
    }

    /// The set has no member.
    pub fn is_empty(&self) -> Predicate {
        !owns(&self.owner, self.attribute)
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;
    use alloc::string::String;

    use super::*;
    use crate::model::typeql::Value;
    use crate::model::typeql::query::Subject;

    #[test]
    fn membership_is_owning_an_equal_value() {
        let tags: SetField<String> = SetField::new(Var::slot(0), "person-tags");
        assert_eq!(
            tags.contains("x"),
            Predicate::Compare {
                subject: Subject::Attribute {
                    owner: Var::slot(0),
                    attribute: "person-tags",
                },
                comparator: Comparator::Eq,
                value: Value::String("x".into()),
            }
        );
    }

    #[test]
    fn an_empty_set_owns_no_value() {
        let tags: SetField<String> = SetField::new(Var::slot(0), "person-tags");
        assert_eq!(
            tags.is_empty(),
            Predicate::Not(Box::new(Predicate::Owns {
                owner: Var::slot(0),
                attribute: "person-tags",
            }))
        );
    }
}
