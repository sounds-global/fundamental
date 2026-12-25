//! [`Field`]: the handle on a required field of a model.

use alloc::string::String;
use core::marker::PhantomData;

use super::single_valued::{compare, one_of, single_valued};
use super::{
    Comparator, GroupKey, Numeric, Operand, Ordered, Predicate, Reducer, ReductionKind, SortKey,
    Text, Var,
};
use crate::model::typeql::{OwnedField, Value, ValueRefusal};

/// The handle on a field that holds exactly one `T`: what a filter compares, a sort orders by
/// and a reduction reduces.
///
/// Which methods it has depends on `T`: every field has `eq`, `ne` and `one_of`; an
/// [`Ordered`] one also `gt`, `gte`, `lt`, `lte`, `asc`, `desc`, `min` and `max`; a [`Text`]
/// one `contains`, `starts_with` and `like`; a [`Numeric`] one `sum`, `mean`, `median` and
/// `std`.
///
/// ```
/// use fundamental_core::model::typeql::query::{Field, Var};
///
/// let name: Field<String> = Field::new(Var::slot(0), "person-name");
/// let wanted = name.starts_with("A") & name.ne("Ada");
/// let order = name.asc();
/// # let _ = (wanted, order);
/// ```
#[derive(Debug)]
pub struct Field<T> {
    owner: Var,
    attribute: &'static str,
    /// `fn() -> T`, so the field's type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> T>,
}

single_valued!(Field, false);

impl<T: OwnedField> Field<T> {
    /// The value is not `value`.
    pub fn ne(&self, value: impl Operand<T>) -> Predicate {
        compare::<T>(&self.owner, self.attribute, Comparator::Ne, value)
    }
}

impl<T: OwnedField> GroupKey for Field<T> {
    type Key = T;

    const OPTIONAL: bool = false;

    fn owner(&self) -> &Var {
        &self.owner
    }

    fn attribute(&self) -> &'static str {
        self.attribute
    }

    fn key(value: Option<Value>) -> Result<T, ValueRefusal> {
        T::from_value(value.ok_or(ValueRefusal::Missing)?)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::model::typeql::query::Subject;

    fn age() -> Field<u8> {
        Field::new(Var::slot(0), "person-age")
    }

    fn compared(comparator: Comparator, value: Value) -> Predicate {
        Predicate::Compare {
            subject: Subject::Attribute {
                owner: Var::slot(0),
                attribute: "person-age",
            },
            comparator,
            value,
        }
    }

    #[test]
    fn each_comparison_binds_its_value_under_its_operator() {
        let age = age();
        assert_eq!(age.eq(1), compared(Comparator::Eq, Value::Integer(1)));
        assert_eq!(age.ne(2), compared(Comparator::Ne, Value::Integer(2)));
        assert_eq!(age.gt(3), compared(Comparator::Gt, Value::Integer(3)));
        assert_eq!(age.gte(4), compared(Comparator::Gte, Value::Integer(4)));
        assert_eq!(age.lt(5), compared(Comparator::Lt, Value::Integer(5)));
        assert_eq!(age.lte(6), compared(Comparator::Lte, Value::Integer(6)));
    }

    #[test]
    fn one_of_several_is_any_of_them_and_of_one_is_that_one() {
        let age = age();
        assert_eq!(
            age.one_of([1, 2]),
            Predicate::Any(vec![
                compared(Comparator::Eq, Value::Integer(1)),
                compared(Comparator::Eq, Value::Integer(2)),
            ])
        );
        assert_eq!(age.one_of([7]), compared(Comparator::Eq, Value::Integer(7)));
    }

    #[test]
    fn one_of_nothing_matches_nothing() {
        let owns = Predicate::Owns {
            owner: Var::slot(0),
            attribute: "person-age",
        };
        assert_eq!(age().one_of([0_u8; 0]), owns.clone() & !owns);
    }

    #[test]
    fn a_text_field_is_searched_by_part_prefix_and_regex() {
        let name: Field<String> = Field::new(Var::slot(0), "person-name");
        assert!(matches!(
            name.contains("d"),
            Predicate::Compare {
                comparator: Comparator::Contains,
                value: Value::String(part),
                ..
            } if part == "d"
        ));
        assert!(matches!(
            name.starts_with("A"),
            Predicate::Prefix { prefix, .. } if prefix == "A"
        ));
        assert!(matches!(
            name.like("^A.*$"),
            Predicate::Like {
                pattern: "^A.*$",
                ..
            }
        ));
    }

    #[test]
    fn a_required_field_sorts_and_reduces_as_one_always_owned() {
        let age = age();
        assert_eq!(
            age.asc(),
            SortKey::new(Var::slot(0), "person-age", false, false)
        );
        assert_eq!(
            age.desc(),
            SortKey::new(Var::slot(0), "person-age", true, false)
        );
        assert_eq!(age.sum().kind, ReductionKind::Sum);
        assert_eq!(age.max().kind, ReductionKind::Max);
        assert!(!age.mean().optional);
    }

    #[test]
    fn a_group_key_is_the_fields_value_and_never_missing() {
        assert_eq!(Field::<u8>::key(Some(Value::Integer(3))), Ok(3));
        assert_eq!(Field::<u8>::key(None), Err(ValueRefusal::Missing));
    }
}
