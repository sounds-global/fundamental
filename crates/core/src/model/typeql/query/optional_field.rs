//! [`OptionalField`]: the handle on an `Option` field of a model.

use alloc::string::String;
use core::marker::PhantomData;

use super::single_valued::{compare, one_of, owns, single_valued};
use super::{
    Comparator, GroupKey, Numeric, Operand, Ordered, Predicate, Reducer, ReductionKind, SortKey,
    Text, Var,
};
use crate::model::typeql::{OwnedField, Value, ValueRefusal};

/// The handle on a field that holds a `T` or nothing.
///
/// It compares as a [`Field`](super::Field) does, and a comparison is false for an instance
/// that holds nothing; [`ne`](Self::ne) is the exception, being true for it as `None != Some(x)`
/// is. [`is_none`](Self::is_none) and [`is_some`](Self::is_some) ask whether a value is there.
///
/// ```
/// use fundamental_core::model::typeql::query::{OptionalField, Var};
///
/// let nickname: OptionalField<String> = OptionalField::new(Var::slot(0), "person-nickname");
/// let unnamed_or_bob = nickname.is_none() | nickname.eq("Bob");
/// # let _ = unnamed_or_bob;
/// ```
#[derive(Debug)]
pub struct OptionalField<T> {
    owner: Var,
    attribute: &'static str,
    /// `fn() -> T`, so the field's type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> T>,
}

single_valued!(OptionalField, true);

impl<T: OwnedField> OptionalField<T> {
    /// The value is not `value`, or there is none: the opposite of [`eq`](Self::eq).
    pub fn ne(&self, value: impl Operand<T>) -> Predicate {
        !self.eq(value)
    }

    /// The field holds nothing.
    pub fn is_none(&self) -> Predicate {
        !self.is_some()
    }

    /// The field holds a value.
    pub fn is_some(&self) -> Predicate {
        owns(&self.owner, self.attribute)
    }
}

impl<T: OwnedField> GroupKey for OptionalField<T> {
    type Key = Option<T>;

    const OPTIONAL: bool = true;

    fn owner(&self) -> &Var {
        &self.owner
    }

    fn attribute(&self) -> &'static str {
        self.attribute
    }

    fn key(value: Option<Value>) -> Result<Option<T>, ValueRefusal> {
        value.map(T::from_value).transpose()
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use super::*;

    fn nickname() -> OptionalField<String> {
        OptionalField::new(Var::slot(0), "person-nickname")
    }

    fn owned() -> Predicate {
        Predicate::Owns {
            owner: Var::slot(0),
            attribute: "person-nickname",
        }
    }

    #[test]
    fn a_value_is_there_or_it_is_not() {
        assert_eq!(nickname().is_some(), owned());
        assert_eq!(nickname().is_none(), Predicate::Not(Box::new(owned())));
    }

    #[test]
    fn not_equal_is_the_opposite_of_equal_so_nothing_is_not_equal_too() {
        let nickname = nickname();
        assert_eq!(
            nickname.ne("Bob"),
            Predicate::Not(Box::new(nickname.eq("Bob")))
        );
    }

    #[test]
    fn an_optional_field_sorts_and_reduces_as_one_that_may_be_missing() {
        let age: OptionalField<u8> = OptionalField::new(Var::slot(0), "person-age");
        assert!(age.asc().optional);
        assert!(age.desc().descending);
        assert!(age.mean().optional);
        assert_eq!(age.min().kind, ReductionKind::Min);
    }

    #[test]
    fn a_group_key_is_none_for_the_group_with_no_value() {
        assert_eq!(OptionalField::<u8>::key(None), Ok(None));
        assert_eq!(
            OptionalField::<u8>::key(Some(Value::Integer(3))),
            Ok(Some(3))
        );
    }
}
