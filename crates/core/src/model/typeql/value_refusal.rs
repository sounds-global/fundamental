//! [`ValueRefusal`]: why a stored value is not the Rust value a field holds.

use core::fmt;

use super::ValueType;

/// Why a [`Value`](super::Value) read from TypeDB cannot become the Rust type of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueRefusal {
    /// The value is of another value type than the field is stored as.
    Mismatch {
        /// The value type the field is stored as.
        expected: ValueType,
        /// The value type that was read.
        found: ValueType,
    },
    /// The integer does not fit the field's narrower integer type.
    OutOfRange {
        /// The integer that was read.
        value: i64,
        /// The Rust type it does not fit.
        target: &'static str,
    },
    /// The string is not written the way the field's type is.
    Malformed {
        /// What the string should have been, such as `a UUID`.
        expected: &'static str,
    },
    /// No value was answered where one always is, such as a count.
    Missing,
}

impl fmt::Display for ValueRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mismatch { expected, found } => {
                write!(f, "expected a `{expected}`, found a `{found}`")
            }
            Self::OutOfRange { value, target } => {
                write!(f, "the integer {value} does not fit a `{target}`")
            }
            Self::Malformed { expected } => write!(f, "the string is not {expected}"),
            Self::Missing => f.write_str("no value was answered, and one always is"),
        }
    }
}

impl core::error::Error for ValueRefusal {}

#[cfg(test)]
mod tests {
    use super::*;

    use alloc::string::ToString;

    #[test]
    fn a_refusal_says_what_was_expected_and_found() {
        let mismatch = ValueRefusal::Mismatch {
            expected: ValueType::Integer,
            found: ValueType::String,
        };
        assert_eq!(
            mismatch.to_string(),
            "expected a `integer`, found a `string`"
        );
        let narrow = ValueRefusal::OutOfRange {
            value: 300,
            target: "u8",
        };
        assert_eq!(narrow.to_string(), "the integer 300 does not fit a `u8`");
        let uuid = ValueRefusal::Malformed { expected: "a UUID" };
        assert_eq!(uuid.to_string(), "the string is not a UUID");
    }
}
