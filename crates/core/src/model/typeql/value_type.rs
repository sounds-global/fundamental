//! [`ValueType`]: what an attribute type holds.

use core::fmt;

/// The value type of a TypeDB attribute type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueType {
    /// `boolean`.
    Boolean,
    /// `integer`: 64-bit signed.
    Integer,
    /// `double`: 64-bit floating point, finite. It can be neither a key nor unique.
    Double,
    /// `decimal`: a 64-bit integer part and 19 fractional digits.
    Decimal,
    /// `string`.
    String,
    /// `date`: a day with no time.
    Date,
    /// `datetime`: a moment with no zone, to the nanosecond.
    Datetime,
    /// `datetime-tz`: a moment with its zone, compared by instant.
    DatetimeTz,
    /// `duration`. It has no order, so it cannot be sorted on.
    Duration,
}

impl ValueType {
    /// The type's name in TypeQL.
    #[must_use]
    pub const fn as_typeql(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Double => "double",
            Self::Decimal => "decimal",
            Self::String => "string",
            Self::Date => "date",
            Self::Datetime => "datetime",
            Self::DatetimeTz => "datetime-tz",
            Self::Duration => "duration",
        }
    }

    /// Whether `other` is this value type, where a constant is evaluated and `==` cannot be
    /// called: an attribute subtype holds what its supertype does.
    #[must_use]
    pub const fn same_as(self, other: Self) -> bool {
        self as u8 == other as u8
    }
}

impl fmt::Display for ValueType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_typeql())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_type_is_written_by_its_typeql_name() {
        assert_eq!(ValueType::DatetimeTz.as_typeql(), "datetime-tz");
        assert_eq!(ValueType::Integer.to_string(), "integer");
    }

    #[test]
    fn a_value_type_is_the_same_as_itself_and_no_other() {
        const { assert!(ValueType::String.same_as(ValueType::String)) };
        assert!(!ValueType::String.same_as(ValueType::Integer));
        assert!(!ValueType::Datetime.same_as(ValueType::DatetimeTz));
    }
}
