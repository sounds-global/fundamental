//! [`RegexLiteral`]: a pattern written as the literal of a TypeQL `@regex`.

use core::fmt::{self, Write as _};

use super::RegexRefusal;

/// A regex written by its [`Display`](fmt::Display) as the double-quoted literal of a `@regex`
/// annotation.
///
/// TypeDB does not read that literal as it reads other strings: `\"` is a double quote, and
/// every other backslash is kept, so `\d` reaches the regex engine as it is written. Only a
/// double quote is escaped here; a [`StringLiteral`](super::StringLiteral) would double each
/// backslash, and the server would then match a backslash.
///
/// ```
/// use fundamental_core::model::typeql::RegexLiteral;
///
/// assert_eq!(RegexLiteral(r"^\d+$").to_string(), r#""^\d+$""#);
/// assert_eq!(RegexLiteral(r#"^"a"$"#).to_string(), r#""^\"a\"$""#);
/// assert!(RegexLiteral::check(r#"^\"a$"#).is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RegexLiteral<'a>(pub &'a str);

impl RegexLiteral<'_> {
    /// Whether the literal can hold `pattern`, so that TypeDB reads back exactly it.
    ///
    /// # Errors
    /// [`RegexRefusal`] for an empty pattern, and for a backslash that escapes a double quote
    /// or the end of the pattern: the literal's own `\"` would take it.
    pub const fn check(pattern: &str) -> Result<(), RegexRefusal> {
        let bytes = pattern.as_bytes();
        if bytes.is_empty() {
            return Err(RegexRefusal::Empty);
        }
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] != b'\\' {
                at += 1;
            } else if at + 1 == bytes.len() {
                return Err(RegexRefusal::TrailingBackslash);
            } else if bytes[at + 1] == b'"' {
                return Err(RegexRefusal::EscapedQuote);
            } else {
                // The backslash and what it escapes.
                at += 2;
            }
        }
        Ok(())
    }
}

impl fmt::Display for RegexLiteral<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.chars() {
            if character == '"' {
                f.write_char('\\')?;
            }
            f.write_char(character)?;
        }
        f.write_char('"')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backslash_is_written_once_and_a_quote_is_escaped() {
        assert_eq!(RegexLiteral(r"^\d{3}\.\[$").to_string(), r#""^\d{3}\.\[$""#);
        assert_eq!(RegexLiteral(r#"a"b"#).to_string(), r#""a\"b""#);
        assert_eq!(RegexLiteral(r#"a\\"b\\"#).to_string(), r#""a\\\"b\\""#);
    }

    #[test]
    fn a_pattern_the_literal_can_hold_is_accepted() {
        for pattern in [r"^\d+$", r#"a"b"#, r"\\", r#"\\""#, r"\\\d", "é\\."] {
            assert_eq!(RegexLiteral::check(pattern), Ok(()), "{pattern}");
        }
    }

    #[test]
    fn an_empty_pattern_is_refused() {
        assert_eq!(RegexLiteral::check(""), Err(RegexRefusal::Empty));
    }

    #[test]
    fn a_backslash_that_escapes_a_quote_is_refused() {
        for pattern in [r#"\""#, r#"a\"b"#, r#"\\\""#] {
            assert_eq!(
                RegexLiteral::check(pattern),
                Err(RegexRefusal::EscapedQuote),
                "{pattern}"
            );
        }
        let said = RegexRefusal::EscapedQuote.to_string();
        assert!(said.contains("Write the quote bare"), "{said}");
    }

    #[test]
    fn a_backslash_that_ends_the_pattern_is_refused() {
        for pattern in ["\\", r"a\\\"] {
            assert_eq!(
                RegexLiteral::check(pattern),
                Err(RegexRefusal::TrailingBackslash),
                "{pattern}"
            );
        }
    }
}
