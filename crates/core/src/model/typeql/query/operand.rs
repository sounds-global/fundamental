//! [`Operand`]: a value a field holding `T` can be compared with.

use alloc::string::String;

use crate::model::typeql::{OwnedField, Value};

/// A value that can stand on the right side of a comparison with a field that holds `T`.
///
/// A `T` and a `&T` can, and a `&str` where the field holds a `String`. Nothing else does, so
/// comparing a field with a value of another type does not compile.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{T}` cannot be compared with `{Self}`",
    label = "expected `{T}`, found `{Self}`",
    note = "A comparison takes a value of the type the model's field holds: `{T}`, or a \
            reference to one."
)]
pub trait Operand<T: OwnedField> {
    /// The value as it is bound to the query.
    fn into_value(self) -> Value;
}

impl<T: OwnedField> Operand<T> for T {
    fn into_value(self) -> Value {
        self.to_value()
    }
}

impl<T: OwnedField> Operand<T> for &T {
    fn into_value(self) -> Value {
        self.to_value()
    }
}

impl Operand<String> for &str {
    fn into_value(self) -> Value {
        Value::String(String::from(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound<T: OwnedField>(operand: impl Operand<T>) -> Value {
        operand.into_value()
    }

    #[test]
    fn a_value_and_a_reference_to_it_are_bound_alike() {
        assert_eq!(bound::<u8>(7), Value::Integer(7));
        assert_eq!(bound::<u8>(&7), Value::Integer(7));
    }

    #[test]
    fn a_string_field_takes_a_str() {
        assert_eq!(bound::<String>("Ada"), Value::String("Ada".into()));
        assert_eq!(
            bound::<String>(String::from("Ada")),
            Value::String("Ada".into())
        );
    }
}
