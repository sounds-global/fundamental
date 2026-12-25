//! [`OwnedField`]: what a model field's type says about the attribute it is stored as.

use super::{AttributeType, AttributeValue, Value, ValueRefusal, ValueType};

/// The type of a model field, as the attribute type an owner stores it under.
///
/// A plain value (`String`, `i64`) is stored under an attribute type of the owner's own, named
/// after the owner and the field. A `#[derive(Attribute)]` newtype is stored under its one
/// shared attribute type, whoever owns it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be a field of a TypeDB model",
    label = "not a TypeDB attribute value",
    note = "A field is a `bool`, an integer up to `i64` or `u32`, an `f64`, a `String`, a `Uuid`, \
            a chrono date or time, or a `#[derive(Attribute)]` newtype over one of these.",
    note = "TypeDB has no lists: a `Vec<T>` field is refused, a `BTreeSet<T>` is a set."
)]
pub trait OwnedField: Sized {
    /// The TypeQL value type the field is stored as.
    const VALUE_TYPE: ValueType;

    /// The shared attribute type the field is stored under, or `None` for a plain value, which
    /// gets an attribute type of its owner's own.
    const SHARED: Option<AttributeType>;

    /// The attribute types the shared one is a subtype of, nearest first. Empty for a plain
    /// value, and for a shared type with no supertype. A schema that declares the field's
    /// owner declares these too.
    const SHARED_ANCESTORS: &'static [AttributeType] = &[];

    /// The label the shared attribute type had before it was renamed, which the next migration
    /// reads. `None` for a plain value: its owner says what its own attribute type was.
    const SHARED_WAS: Option<&'static str> = None;

    /// The field's value as TypeDB stores it.
    fn to_value(&self) -> Value;

    /// The field's value of one read from TypeDB.
    ///
    /// # Errors
    /// [`ValueRefusal`] when `value` is of another value type, or does not fit this type.
    fn from_value(value: Value) -> Result<Self, ValueRefusal>;
}

impl<T: AttributeValue> OwnedField for T {
    const VALUE_TYPE: ValueType = T::VALUE_TYPE;
    const SHARED: Option<AttributeType> = None;

    fn to_value(&self) -> Value {
        AttributeValue::to_value(self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        <T as AttributeValue>::from_value(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_value_is_stored_under_no_shared_type() {
        assert_eq!(<i64 as OwnedField>::VALUE_TYPE, ValueType::Integer);
        assert_eq!(<i64 as OwnedField>::SHARED, None);
        assert_eq!(OwnedField::to_value(&3_i64), Value::Integer(3));
        assert_eq!(<i64 as OwnedField>::from_value(Value::Integer(3)), Ok(3));
    }
}
