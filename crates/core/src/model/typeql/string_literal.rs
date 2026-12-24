//! [`StringLiteral`]: text written as a TypeQL string literal.

use core::fmt::{self, Write as _};

/// Text written by its [`Display`](fmt::Display) as a double-quoted TypeQL string literal, with
/// what the grammar reserves escaped.
///
/// For the literals a schema holds, such as a `@values` entry. A query's values are never
/// written into its text: they are bound beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StringLiteral<'a>(pub &'a str);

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
    fn a_line_break_is_written_as_its_escape() {
        assert_eq!(StringLiteral("a\nb\tc").to_string(), r#""a\nb\tc""#);
    }
}
