//! [`AttributeValue`]: a Rust type an attribute can hold.

use alloc::string::{String, ToString as _};

use super::{Value, ValueRefusal, ValueType};
use crate::model::Identifier;

/// A Rust type whose values a TypeDB attribute can hold, and the value type it is stored as.
///
/// Implemented for the types below. `u64` and wider have no impl: a TypeDB `integer` is 64-bit
/// signed and would not hold every one of them. `f32` has none either: a `double` read back
/// would have to be narrowed.
///
/// A typed id from `#[derive(Identifier)]` is one too, stored as the value it wraps: an
/// entity's `#[entity(id)]` field and the role fields that hold it can be a `PersonId` where
/// they would be a `Uuid`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be stored in a TypeDB attribute",
    label = "not a TypeDB attribute value",
    note = "A field is a `bool`, an integer up to `i64` or `u32`, an `f64`, a `String`, a `Uuid`, \
            a chrono date or time, or a `#[derive(Attribute)]` newtype over one of these.",
    note = "TypeDB has no lists: a `Vec<T>` field is refused, a `BTreeSet<T>` is a set."
)]
pub trait AttributeValue: Sized {
    /// The TypeQL value type this Rust type is stored as.
    const VALUE_TYPE: ValueType;

    /// The value as TypeDB stores it.
    fn to_value(&self) -> Value;

    /// The Rust value of one read from TypeDB.
    ///
    /// # Errors
    /// [`ValueRefusal`] when `value` is of another value type, or does not fit this type.
    fn from_value(value: Value) -> Result<Self, ValueRefusal>;
}

/// The refusal of a `found` value where an `expected` value type is stored.
fn mismatch(expected: ValueType, found: &Value) -> ValueRefusal {
    ValueRefusal::Mismatch {
        expected,
        found: found.value_type(),
    }
}

impl AttributeValue for bool {
    const VALUE_TYPE: ValueType = ValueType::Boolean;

    fn to_value(&self) -> Value {
        Value::Boolean(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::Boolean(flag) => Ok(flag),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

impl AttributeValue for i64 {
    const VALUE_TYPE: ValueType = ValueType::Integer;

    fn to_value(&self) -> Value {
        Value::Integer(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::Integer(number) => Ok(number),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

macro_rules! narrower_integer {
    ($($rust:ty),+ $(,)?) => {
        $(impl AttributeValue for $rust {
            const VALUE_TYPE: ValueType = ValueType::Integer;

            fn to_value(&self) -> Value {
                Value::Integer(i64::from(*self))
            }

            fn from_value(value: Value) -> Result<Self, ValueRefusal> {
                let number = i64::from_value(value)?;
                Self::try_from(number).map_err(|_| ValueRefusal::OutOfRange {
                    value: number,
                    target: stringify!($rust),
                })
            }
        })+
    };
}

narrower_integer!(i8, i16, i32, u8, u16, u32);

impl AttributeValue for f64 {
    const VALUE_TYPE: ValueType = ValueType::Double;

    fn to_value(&self) -> Value {
        Value::Double(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::Double(number) => Ok(number),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

impl AttributeValue for String {
    const VALUE_TYPE: ValueType = ValueType::String;

    fn to_value(&self) -> Value {
        Value::String(self.clone())
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::String(text) => Ok(text),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

/// Stored as its hyphenated lower-case string.
impl AttributeValue for uuid::Uuid {
    const VALUE_TYPE: ValueType = ValueType::String;

    fn to_value(&self) -> Value {
        Value::String(self.to_string())
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        let text = String::from_value(value)?;
        Self::parse_str(&text).map_err(|_| ValueRefusal::Malformed { expected: "a UUID" })
    }
}

#[cfg(feature = "chrono")]
impl AttributeValue for chrono::NaiveDate {
    const VALUE_TYPE: ValueType = ValueType::Date;

    fn to_value(&self) -> Value {
        Value::Date(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::Date(date) => Ok(date),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

#[cfg(feature = "chrono")]
impl AttributeValue for chrono::NaiveDateTime {
    const VALUE_TYPE: ValueType = ValueType::Datetime;

    fn to_value(&self) -> Value {
        Value::Datetime(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::Datetime(moment) => Ok(moment),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

#[cfg(feature = "chrono")]
impl AttributeValue for chrono::DateTime<chrono::FixedOffset> {
    const VALUE_TYPE: ValueType = ValueType::DatetimeTz;

    fn to_value(&self) -> Value {
        Value::DatetimeTz(*self)
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        match value {
            Value::DatetimeTz(moment) => Ok(moment),
            other => Err(mismatch(Self::VALUE_TYPE, &other)),
        }
    }
}

/// Stored at offset zero, and read back as the same instant whatever zone it was stored in.
#[cfg(feature = "chrono")]
impl AttributeValue for chrono::DateTime<chrono::Utc> {
    const VALUE_TYPE: ValueType = ValueType::DatetimeTz;

    fn to_value(&self) -> Value {
        Value::DatetimeTz(self.fixed_offset())
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        chrono::DateTime::<chrono::FixedOffset>::from_value(value)
            .map(|moment| moment.with_timezone(&chrono::Utc))
    }
}

/// A typed id is stored as the value it wraps, and read back as the id of that value.
impl<I> AttributeValue for I
where
    I: Identifier,
    I::Inner: AttributeValue,
{
    const VALUE_TYPE: ValueType = <I::Inner as AttributeValue>::VALUE_TYPE;

    fn to_value(&self) -> Value {
        self.as_inner().to_value()
    }

    fn from_value(value: Value) -> Result<Self, ValueRefusal> {
        <I::Inner as AttributeValue>::from_value(value).map(Self::from_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct PersonId(uuid::Uuid);

    impl Identifier for PersonId {
        type Inner = uuid::Uuid;

        fn from_inner(inner: uuid::Uuid) -> Self {
            Self(inner)
        }

        fn as_inner(&self) -> &uuid::Uuid {
            &self.0
        }

        fn into_inner(self) -> uuid::Uuid {
            self.0
        }
    }

    #[test]
    fn a_typed_id_is_stored_as_the_value_it_wraps() {
        let id = PersonId(uuid::Uuid::from_u128(7));
        assert_eq!(<PersonId as AttributeValue>::VALUE_TYPE, ValueType::String);
        assert_eq!(id.to_value(), id.0.to_value());
        assert_eq!(PersonId::from_value(id.to_value()), Ok(id));
        assert_eq!(
            PersonId::from_value(Value::String("nope".into())),
            Err(ValueRefusal::Malformed { expected: "a UUID" })
        );
    }

    #[test]
    fn a_rust_type_names_the_value_type_it_is_stored_as() {
        assert_eq!(<bool as AttributeValue>::VALUE_TYPE, ValueType::Boolean);
        assert_eq!(<u32 as AttributeValue>::VALUE_TYPE, ValueType::Integer);
        assert_eq!(<f64 as AttributeValue>::VALUE_TYPE, ValueType::Double);
        assert_eq!(<String as AttributeValue>::VALUE_TYPE, ValueType::String);
        assert_eq!(
            <uuid::Uuid as AttributeValue>::VALUE_TYPE,
            ValueType::String
        );
    }

    #[test]
    fn a_value_comes_back_as_it_went() {
        assert_eq!(bool::from_value(true.to_value()), Ok(true));
        assert_eq!(i64::from_value(i64::MIN.to_value()), Ok(i64::MIN));
        assert_eq!(u32::from_value(u32::MAX.to_value()), Ok(u32::MAX));
        assert_eq!(f64::from_value(0.25_f64.to_value()), Ok(0.25));
        assert_eq!(
            String::from_value("Ada".to_string().to_value()),
            Ok("Ada".to_string())
        );
        let id = uuid::Uuid::from_u128(7);
        assert_eq!(uuid::Uuid::from_value(id.to_value()), Ok(id));
    }

    #[test]
    fn an_integer_too_wide_for_the_field_is_refused() {
        assert_eq!(
            u8::from_value(Value::Integer(300)),
            Err(ValueRefusal::OutOfRange {
                value: 300,
                target: "u8"
            })
        );
        assert_eq!(
            u32::from_value(Value::Integer(-1)),
            Err(ValueRefusal::OutOfRange {
                value: -1,
                target: "u32"
            })
        );
    }

    #[test]
    fn a_value_of_another_type_is_refused() {
        assert_eq!(
            i64::from_value(Value::String("3".into())),
            Err(ValueRefusal::Mismatch {
                expected: ValueType::Integer,
                found: ValueType::String
            })
        );
    }

    #[test]
    fn a_string_that_is_no_uuid_is_refused() {
        assert_eq!(
            uuid::Uuid::from_value(Value::String("nope".into())),
            Err(ValueRefusal::Malformed { expected: "a UUID" })
        );
    }

    #[cfg(feature = "chrono")]
    #[test]
    fn a_utc_moment_is_the_same_instant_whatever_zone_it_was_stored_in() {
        use chrono::TimeZone as _;

        let stored = chrono::FixedOffset::east_opt(3600)
            .expect("an hour east")
            .with_ymd_and_hms(2026, 12, 25, 13, 0, 0)
            .single()
            .expect("a moment");
        let read = chrono::DateTime::<chrono::Utc>::from_value(Value::DatetimeTz(stored));
        assert_eq!(
            read.map(|moment| moment.to_rfc3339()),
            Ok("2026-12-25T12:00:00+00:00".into())
        );
        assert_eq!(
            <chrono::NaiveDate as AttributeValue>::VALUE_TYPE,
            ValueType::Date
        );
    }
}
