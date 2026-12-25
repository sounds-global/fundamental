//! What [`Field`](super::Field) and [`OptionalField`](super::OptionalField) share: a handle on
//! an attribute an instance owns at most one of.

use alloc::vec::Vec;

use super::{Comparator, Operand, Predicate, Subject, Var};
use crate::model::typeql::OwnedField;

/// `owner`'s `attribute` compares to `value` as `comparator` says.
pub(super) fn compare<T: OwnedField>(
    owner: &Var,
    attribute: &'static str,
    comparator: Comparator,
    value: impl Operand<T>,
) -> Predicate {
    Predicate::Compare {
        subject: Subject::Attribute {
            owner: owner.clone(),
            attribute,
        },
        comparator,
        value: value.into_value(),
    }
}

/// `owner` owns at least one `attribute`.
pub(super) fn owns(owner: &Var, attribute: &'static str) -> Predicate {
    Predicate::Owns {
        owner: owner.clone(),
        attribute,
    }
}

/// `owner`'s `attribute` is one of `values`. Of no values it is none, so nothing matches.
pub(super) fn one_of<T: OwnedField, V: Operand<T>>(
    owner: &Var,
    attribute: &'static str,
    values: impl IntoIterator<Item = V>,
) -> Predicate {
    let mut either: Vec<Predicate> = values
        .into_iter()
        .map(|value| compare::<T>(owner, attribute, Comparator::Eq, value))
        .collect();
    match either.len() {
        0 => owns(owner, attribute) & !owns(owner, attribute),
        1 => either.remove(0),
        _ => Predicate::Any(either),
    }
}

/// The methods of a handle on an attribute owned at most once. `$optional` says whether an
/// instance may own none.
macro_rules! single_valued {
    ($field:ident, $optional:literal) => {
        // Unbounded, so that a model's field of a type TypeDB cannot hold is refused once,
        // where the model is declared, and not again by its handle.
        impl<T> $field<T> {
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

        impl<T: OwnedField> $field<T> {
            /// The value is `value`.
            pub fn eq(&self, value: impl Operand<T>) -> Predicate {
                compare::<T>(&self.owner, self.attribute, Comparator::Eq, value)
            }

            /// The value is one of `values`. Of no values it is none, so nothing matches.
            pub fn one_of<V: Operand<T>>(&self, values: impl IntoIterator<Item = V>) -> Predicate {
                one_of::<T, V>(&self.owner, self.attribute, values)
            }
        }

        // Each bound is on its method and not on the block, so that a field of a type with no
        // order, text or sum is refused with that trait's own message.
        impl<T: OwnedField> $field<T> {
            /// The value is greater than `value`.
            pub fn gt(&self, value: impl Operand<T>) -> Predicate
            where
                T: Ordered,
            {
                compare::<T>(&self.owner, self.attribute, Comparator::Gt, value)
            }

            /// The value is `value` or greater.
            pub fn gte(&self, value: impl Operand<T>) -> Predicate
            where
                T: Ordered,
            {
                compare::<T>(&self.owner, self.attribute, Comparator::Gte, value)
            }

            /// The value is less than `value`.
            pub fn lt(&self, value: impl Operand<T>) -> Predicate
            where
                T: Ordered,
            {
                compare::<T>(&self.owner, self.attribute, Comparator::Lt, value)
            }

            /// The value is `value` or less.
            pub fn lte(&self, value: impl Operand<T>) -> Predicate
            where
                T: Ordered,
            {
                compare::<T>(&self.owner, self.attribute, Comparator::Lte, value)
            }

            /// Sorts by this field, the least first.
            pub fn asc(&self) -> SortKey
            where
                T: Ordered,
            {
                SortKey::new(self.owner.clone(), self.attribute, false, $optional)
            }

            /// Sorts by this field, the greatest first.
            pub fn desc(&self) -> SortKey
            where
                T: Ordered,
            {
                SortKey::new(self.owner.clone(), self.attribute, true, $optional)
            }

            /// The least value, or `None` of no values.
            pub fn min(&self) -> Reducer<Option<T>>
            where
                T: Ordered,
            {
                self.reducer(ReductionKind::Min)
            }

            /// The greatest value, or `None` of no values.
            pub fn max(&self) -> Reducer<Option<T>>
            where
                T: Ordered,
            {
                self.reducer(ReductionKind::Max)
            }
        }

        impl<T: OwnedField> $field<T> {
            /// The value holds `part`, whatever the case of either.
            pub fn contains(&self, part: impl Into<String>) -> Predicate
            where
                T: Text,
            {
                let part: String = part.into();
                compare::<String>(&self.owner, self.attribute, Comparator::Contains, part)
            }

            /// The value starts with `prefix`, byte for byte.
            ///
            /// TypeDB has no such operator and takes a regex as a literal only, so this lowers
            /// to a range of two bound values: from `prefix` up to the next string that does
            /// not start with it.
            pub fn starts_with(&self, prefix: impl Into<String>) -> Predicate
            where
                T: Text,
            {
                Predicate::Prefix {
                    owner: self.owner.clone(),
                    attribute: self.attribute,
                    prefix: prefix.into(),
                }
            }

            /// The value matches the regex `pattern`.
            ///
            /// TypeDB takes a regex as a literal only, so `pattern` is written into the query,
            /// escaped, and is `'static` so that it is the developer's and never a user's input.
            pub fn like(&self, pattern: &'static str) -> Predicate
            where
                T: Text,
            {
                Predicate::Like {
                    owner: self.owner.clone(),
                    attribute: self.attribute,
                    pattern,
                }
            }
        }

        impl<T: OwnedField> $field<T> {
            /// The sum of the values: zero of no values.
            pub fn sum(&self) -> Reducer<T::Sum>
            where
                T: Numeric,
            {
                self.reducer(ReductionKind::Sum)
            }

            /// The arithmetic mean of the values, or `None` of no values.
            pub fn mean(&self) -> Reducer<Option<f64>>
            where
                T: Numeric,
            {
                self.reducer(ReductionKind::Mean)
            }

            /// The median of the values, or `None` of no values.
            pub fn median(&self) -> Reducer<Option<f64>>
            where
                T: Numeric,
            {
                self.reducer(ReductionKind::Median)
            }

            /// The sample standard deviation of the values, or `None` of fewer than two.
            pub fn std(&self) -> Reducer<Option<f64>>
            where
                T: Numeric,
            {
                self.reducer(ReductionKind::Std)
            }
        }

        impl<T> $field<T> {
            fn reducer<V>(&self, kind: ReductionKind) -> Reducer<V> {
                Reducer::new(kind, self.owner.clone(), self.attribute, $optional)
            }
        }
    };
}
pub(super) use single_valued;
