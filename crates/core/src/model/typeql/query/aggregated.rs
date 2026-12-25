//! [`Aggregated`]: the handle a `having` condition is written on.

use core::marker::PhantomData;

use super::{Comparator, Operand, Predicate, Reduced, Subject};

/// The value reduced for each group, for a `having` condition to compare.
///
/// ```
/// use fundamental_core::model::typeql::query::{Aggregated, Predicate};
///
/// let count: Aggregated<u64> = Aggregated::new();
/// let busy: Predicate = count.gte(2) & count.lt(10);
/// # let _ = busy;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aggregated<V> {
    /// `fn() -> V`, so the value's type cannot change the handle's auto traits.
    reduced: PhantomData<fn() -> V>,
}

impl<V: Reduced> Aggregated<V> {
    /// The handle on a group's reduced value.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            reduced: PhantomData,
        }
    }

    fn compare(comparator: Comparator, value: impl Operand<V::Operand>) -> Predicate {
        Predicate::Compare {
            subject: Subject::Reduced,
            comparator,
            value: value.into_value(),
        }
    }

    /// The reduced value is `value`.
    pub fn eq(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Eq, value)
    }

    /// The reduced value is not `value`.
    pub fn ne(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Ne, value)
    }

    /// The reduced value is greater than `value`.
    pub fn gt(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Gt, value)
    }

    /// The reduced value is `value` or greater.
    pub fn gte(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Gte, value)
    }

    /// The reduced value is less than `value`.
    pub fn lt(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Lt, value)
    }

    /// The reduced value is `value` or less.
    pub fn lte(&self, value: impl Operand<V::Operand>) -> Predicate {
        Self::compare(Comparator::Lte, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::typeql::Value;

    #[test]
    fn a_having_condition_compares_the_reduced_value_with_a_bound_one() {
        let count: Aggregated<u64> = Aggregated::new();
        assert_eq!(
            count.gt(1),
            Predicate::Compare {
                subject: Subject::Reduced,
                comparator: Comparator::Gt,
                value: Value::Integer(1),
            }
        );
    }

    #[test]
    fn an_optional_reduction_is_compared_with_the_value_it_may_hold() {
        let mean: Aggregated<Option<f64>> = Aggregated::new();
        assert_eq!(
            mean.lte(0.5),
            Predicate::Compare {
                subject: Subject::Reduced,
                comparator: Comparator::Lte,
                value: Value::Double(0.5),
            }
        );
    }
}
