//! [`OwnedField`]: what a model field's type says about the attribute it is stored as.

use super::{AttributeType, AttributeValue, ValueType};

/// The type of a model field, as the attribute type an owner stores it under.
///
/// A plain value (`String`, `i64`) is stored under an attribute type of the owner's own, named
/// after the owner and the field. A `#[derive(Attribute)]` newtype is stored under its one
/// shared attribute type, whoever owns it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be a field of a TypeDB model",
    label = "not a TypeDB attribute value",
    note = "A field is a `bool`, an integer up to `i64` or `u32`, an `f32` or `f64`, a `String`, \
            a `Uuid`, a chrono date or time, or a `#[derive(Attribute)]` newtype over one of these.",
    note = "TypeDB has no lists: a `Vec<T>` field is refused, a `BTreeSet<T>` is a set."
)]
pub trait OwnedField {
    /// The TypeQL value type the field is stored as.
    const VALUE_TYPE: ValueType;

    /// The shared attribute type the field is stored under, or `None` for a plain value, which
    /// gets an attribute type of its owner's own.
    const SHARED: Option<AttributeType>;
}

impl<T: AttributeValue> OwnedField for T {
    const VALUE_TYPE: ValueType = T::VALUE_TYPE;
    const SHARED: Option<AttributeType> = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_value_is_stored_under_no_shared_type() {
        assert_eq!(<i64 as OwnedField>::VALUE_TYPE, ValueType::Integer);
        assert_eq!(<i64 as OwnedField>::SHARED, None);
    }
}
