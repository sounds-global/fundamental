//! [`LabelRefusal`]: why a name cannot be a TypeQL label.

use core::fmt;

/// Why [`check_label`](super::check_label) refused a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LabelRefusal {
    /// The name is empty.
    Empty,
    /// The name starts with a character a label cannot start with: a digit, a hyphen, or a
    /// character outside ASCII.
    StartsWith(char),
    /// The name holds a character a label cannot hold. A `.` is TypeQL's fetch operator and a
    /// `:` scopes a role, so neither can be part of a label.
    Holds(char),
    /// The name is a word TypeQL keeps for itself, such as `match`, `entity` or `string`.
    Reserved,
}

impl fmt::Display for LabelRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a label cannot be empty"),
            Self::StartsWith(character) => write!(
                f,
                "a label starts with an ASCII letter or `_`, not `{character}`"
            ),
            Self::Holds(character) => write!(
                f,
                "a label holds ASCII letters, digits, `_` and `-` only, not `{character}`"
            ),
            Self::Reserved => f.write_str("the label is a word TypeQL reserves"),
        }
    }
}

impl core::error::Error for LabelRefusal {}
