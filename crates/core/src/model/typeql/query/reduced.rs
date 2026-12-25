//! [`Reduced`]: what a `reduce` stage answers, as a Rust type.

use crate::model::typeql::{OwnedField, Value, ValueRefusal, ValueType};

/// A Rust type one reduced value is read as: a count, a sum, or the optional least, greatest or
/// mean of a group.
pub trait Reduced: Sized {
    /// The type a `having` condition compares the reduced value with.
    type Operand: OwnedField;

    /// The Rust value of what TypeDB answered: `None` when it reduced nothing, as the mean of
    /// an empty group is.
    ///
    /// # Errors
    /// [`ValueRefusal`] when `value` is of another value type, does not fit, or is missing
    /// where the reduction always answers.
    fn from_reduced(value: Option<Value>) -> Result<Self, ValueRefusal>;
}

/// A count is never negative.
impl Reduced for u64 {
    type Operand = i64;

    fn from_reduced(value: Option<Value>) -> Result<Self, ValueRefusal> {
        let count = i64::from_reduced(value)?;
        Self::try_from(count).map_err(|_| ValueRefusal::OutOfRange {
            value: count,
            target: "u64",
        })
    }
}

impl Reduced for i64 {
    type Operand = Self;

    fn from_reduced(value: Option<Value>) -> Result<Self, ValueRefusal> {
        match value {
            Some(Value::Integer(number)) => Ok(number),
            Some(other) => Err(ValueRefusal::Mismatch {
                expected: ValueType::Integer,
                found: other.value_type(),
            }),
            None => Err(ValueRefusal::Missing),
        }
    }
}

/// The sum of no doubles is answered as the integer zero.
impl Reduced for f64 {
    type Operand = Self;

    fn from_reduced(value: Option<Value>) -> Result<Self, ValueRefusal> {
        match value {
            Some(Value::Double(number)) => Ok(number),
            Some(Value::Integer(0)) => Ok(0.0),
            Some(other) => Err(ValueRefusal::Mismatch {
                expected: ValueType::Double,
                found: other.value_type(),
            }),
            None => Err(ValueRefusal::Missing),
        }
    }
}

impl<T: OwnedField> Reduced for Option<T> {
    type Operand = T;

    fn from_reduced(value: Option<Value>) -> Result<Self, ValueRefusal> {
        value.map(T::from_value).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_read_from_an_integer_that_is_not_negative() {
        assert_eq!(u64::from_reduced(Some(Value::Integer(3))), Ok(3));
        assert_eq!(
            u64::from_reduced(Some(Value::Integer(-1))),
            Err(ValueRefusal::OutOfRange {
                value: -1,
                target: "u64"
            })
        );
    }

    #[test]
    fn a_sum_is_read_as_its_number() {
        assert_eq!(i64::from_reduced(Some(Value::Integer(-4))), Ok(-4));
        assert_eq!(f64::from_reduced(Some(Value::Double(0.5))), Ok(0.5));
        assert_eq!(f64::from_reduced(Some(Value::Integer(0))), Ok(0.0));
    }

    #[test]
    fn a_number_of_another_type_is_refused() {
        assert_eq!(
            i64::from_reduced(Some(Value::Double(1.0))),
            Err(ValueRefusal::Mismatch {
                expected: ValueType::Integer,
                found: ValueType::Double
            })
        );
        assert!(f64::from_reduced(Some(Value::Integer(2))).is_err());
        assert_eq!(i64::from_reduced(None), Err(ValueRefusal::Missing));
        assert_eq!(f64::from_reduced(None), Err(ValueRefusal::Missing));
    }

    #[test]
    fn an_optional_reduction_is_none_when_nothing_was_reduced() {
        assert_eq!(Option::<f64>::from_reduced(None), Ok(None));
        assert_eq!(
            Option::<u8>::from_reduced(Some(Value::Integer(36))),
            Ok(Some(36))
        );
        assert!(Option::<u8>::from_reduced(Some(Value::Integer(300))).is_err());
    }
}
