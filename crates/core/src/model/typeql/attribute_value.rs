//! [`AttributeValue`]: a Rust type an attribute can hold.

use super::ValueType;

#[cfg(not(feature = "std"))]
use alloc::string::String;

/// A Rust type whose values a TypeDB attribute can hold, and the value type it is stored as.
///
/// Implemented for the types below. `u64` and wider have no impl: a TypeDB `integer` is 64-bit
/// signed and would not hold every one of them.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be stored in a TypeDB attribute",
    label = "not a TypeDB attribute value",
    note = "A field is a `bool`, an integer up to `i64` or `u32`, an `f32` or `f64`, a `String`, \
            a `Uuid`, a chrono date or time, or a `#[derive(Attribute)]` newtype over one of these.",
    note = "TypeDB has no lists: a `Vec<T>` field is refused, a `BTreeSet<T>` is a set."
)]
pub trait AttributeValue {
    /// The TypeQL value type this Rust type is stored as.
    const VALUE_TYPE: ValueType;
}

macro_rules! stored_as {
    ($value_type:ident: $($rust:ty),+ $(,)?) => {
        $(impl AttributeValue for $rust {
            const VALUE_TYPE: ValueType = ValueType::$value_type;
        })+
    };
}

stored_as!(Boolean: bool);
stored_as!(Integer: i8, i16, i32, i64, u8, u16, u32);
stored_as!(Double: f32, f64);
stored_as!(String: String, uuid::Uuid);

#[cfg(feature = "chrono")]
stored_as!(Date: chrono::NaiveDate);
#[cfg(feature = "chrono")]
stored_as!(Datetime: chrono::NaiveDateTime);
#[cfg(feature = "chrono")]
stored_as!(DatetimeTz: chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::FixedOffset>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rust_type_names_the_value_type_it_is_stored_as() {
        assert_eq!(<bool as AttributeValue>::VALUE_TYPE, ValueType::Boolean);
        assert_eq!(<u32 as AttributeValue>::VALUE_TYPE, ValueType::Integer);
        assert_eq!(<f32 as AttributeValue>::VALUE_TYPE, ValueType::Double);
        assert_eq!(<String as AttributeValue>::VALUE_TYPE, ValueType::String);
        assert_eq!(
            <uuid::Uuid as AttributeValue>::VALUE_TYPE,
            ValueType::String
        );
    }

    #[cfg(feature = "chrono")]
    #[test]
    fn a_chrono_type_is_a_date_or_a_moment() {
        assert_eq!(
            <chrono::NaiveDate as AttributeValue>::VALUE_TYPE,
            ValueType::Date
        );
        assert_eq!(
            <chrono::DateTime<chrono::Utc> as AttributeValue>::VALUE_TYPE,
            ValueType::DatetimeTz
        );
    }
}
