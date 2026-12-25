//! [`RegexRefusal`]: why a pattern cannot be the literal of a `@regex`.

use core::fmt;

/// Why [`RegexLiteral::check`](super::RegexLiteral::check) refused a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RegexRefusal {
    /// The pattern is empty, which TypeDB refuses.
    Empty,
    /// A double quote follows a backslash that escapes it. TypeDB reads `\"` in the literal
    /// as the quote alone, so the backslash cannot be stored.
    EscapedQuote,
    /// The pattern ends in a backslash that escapes nothing.
    TrailingBackslash,
}

impl fmt::Display for RegexRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "a regex cannot be empty",
            Self::EscapedQuote => {
                "a regex cannot hold a backslash that escapes a double quote: TypeDB reads \
                 `\\\"` in a `@regex` as the quote alone. Write the quote bare, which means \
                 the same to the regex"
            }
            Self::TrailingBackslash => "a regex cannot end in a backslash that escapes nothing",
        })
    }
}

impl core::error::Error for RegexRefusal {}
