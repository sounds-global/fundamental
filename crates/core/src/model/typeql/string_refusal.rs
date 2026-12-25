//! [`StringRefusal`]: why a string cannot be a value a constraint names.

use core::fmt;

/// Why [`StringLiteral::check`](super::StringLiteral::check) refused a string.
///
/// TypeDB prints a string of its schema with each double quote escaped and nothing else, so
/// an odd run of backslashes that stands before a quote, or before the end, is printed as
/// text its own parser cannot read: the schema of a database that holds one cannot be read
/// back. An even run is read as that many, and is fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StringRefusal {
    /// An odd run of backslashes stands right before a double quote.
    BackslashBeforeQuote,
    /// The string ends in an odd run of backslashes.
    TrailingBackslash,
}

impl fmt::Display for StringRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BackslashBeforeQuote => {
                "a value a constraint names cannot hold one backslash (or any odd run) right \
                 before a double quote: TypeDB prints the schema that holds it as text it \
                 cannot read back"
            }
            Self::TrailingBackslash => {
                "a value a constraint names cannot end in one backslash (or any odd run): \
                 TypeDB prints the schema that holds it as text it cannot read back"
            }
        })
    }
}

impl core::error::Error for StringRefusal {}
