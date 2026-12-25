//! [`StringLiteral`]: text written as a TypeQL string literal.

use core::fmt::{self, Write as _};

use super::StringRefusal;

/// Text written by its [`Display`](fmt::Display) as a double-quoted TypeQL string literal, with
/// what the grammar reserves escaped.
///
/// For the literals a schema holds, such as a `@values` entry. A query's values are never
/// written into its text: they are bound beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StringLiteral<'a>(pub &'a str);

impl StringLiteral<'_> {
    /// Whether `value` can be a string a `@values` or a `@range` names, so that the schema
    /// holding it is read back from TypeDB as it was written.
    ///
    /// A backslash anywhere else is fine: `C:\temp` is a value like any other.
    ///
    /// # Errors
    /// [`StringRefusal`] for an odd run of backslashes right before a double quote or at the
    /// end: one backslash, or three.
    pub const fn check(value: &str) -> Result<(), StringRefusal> {
        let bytes = value.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] != b'\\' {
                at += 1;
            } else if at + 1 == bytes.len() {
                return Err(StringRefusal::TrailingBackslash);
            } else if bytes[at + 1] == b'"' {
                return Err(StringRefusal::BackslashBeforeQuote);
            } else if bytes[at + 1] == b'\\' {
                // Two backslashes are printed as text that reads as one escaped: an even
                // run hides nothing after it.
                at += 2;
            } else {
                at += 1;
            }
        }
        Ok(())
    }
}

impl fmt::Display for StringLiteral<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.chars() {
            match character {
                '"' => f.write_str("\\\"")?,
                '\\' => f.write_str("\\\\")?,
                '\n' => f.write_str("\\n")?,
                '\r' => f.write_str("\\r")?,
                '\t' => f.write_str("\\t")?,
                other => f.write_char(other)?,
            }
        }
        f.write_char('"')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_and_a_backslash_are_escaped() {
        assert_eq!(StringLiteral(r#"a"b\c"#).to_string(), r#""a\"b\\c""#);
    }

    #[test]
    fn an_odd_run_of_backslashes_is_refused_before_a_quote_and_at_the_end() {
        for value in [
            r"a\b",
            r"C:\temp\x",
            r#"q"t"#,
            r"\\x",
            r"a\\",
            r#"a\\"b"#,
            "",
        ] {
            assert_eq!(StringLiteral::check(value), Ok(()), "{value}");
        }
        for value in [r#"a\"b"#, r#"\\\""#] {
            assert_eq!(
                StringLiteral::check(value),
                Err(StringRefusal::BackslashBeforeQuote),
                "{value}"
            );
        }
        for value in [r"a\", r"\\\"] {
            assert_eq!(
                StringLiteral::check(value),
                Err(StringRefusal::TrailingBackslash),
                "{value}"
            );
        }
    }

    #[test]
    fn a_line_break_is_written_as_its_escape() {
        assert_eq!(StringLiteral("a\nb\tc").to_string(), r#""a\nb\tc""#);
    }
}
