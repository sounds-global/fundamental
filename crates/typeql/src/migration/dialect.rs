//! [`Dialect`]: which of TypeDB's two spellings of a literal a schema text is in.

use fundamental_core::model::typeql::StringLiteral;
use typeql::value::StringLiteral as Quoted;

use super::server_spelling::server_spelling;

/// How the literals of a schema text are spelled: TypeDB does not print a constraint's value
/// the way its parser reads one.
///
/// A [`literal`](Self::literal) read in either is the same text, so a schema read from a
/// snapshot, from the models and from the database compares equal when it is the same schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// Text the parser is to read: what the models, a snapshot and a migration hold. A string
    /// escapes `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, `\b`, `\f` and `\uXXXX`, and any other
    /// value is spelled as the developer spelled it.
    Written,
    /// Text the server printed: the schema a database answers. A string escapes `\"` only, so a
    /// backslash and a line break stand for themselves, and every other value is in the
    /// server's one spelling of it.
    Printed,
}

impl Dialect {
    /// The literal `text`, read in this dialect, as the one spelling a [`SchemaModel`] holds:
    /// a string as [`StringLiteral`] writes its value, and any other value as the server
    /// prints it.
    ///
    /// A literal that cannot be read is kept as it is, for the server to refuse.
    ///
    /// [`SchemaModel`]: super::SchemaModel
    pub(crate) fn literal(self, text: &str) -> String {
        self.read(text).unwrap_or_else(|| text.to_owned())
    }

    /// [`literal`](Self::literal), or `None` when TypeDB does not take `text` as a value: it
    /// is no literal, its escapes cannot be read, or it names a value there is none of, such
    /// as the 30th of February.
    pub(crate) fn read(self, text: &str) -> Option<String> {
        match self.string(text) {
            Some(value) => value.map(|value| StringLiteral(&value).to_string()),
            None => {
                let literal = typeql::parse_value(text).ok()?;
                server_spelling(&literal)
            }
        }
    }

    /// The value of `text` when it is a string literal, `Some(None)` when its escapes cannot
    /// be read, and `None` when it is no string.
    pub(crate) fn string(self, text: &str) -> Option<Option<String>> {
        let quote = text
            .chars()
            .next()
            .filter(|first| matches!(first, '"' | '\''))?;
        if text.len() < 2 || !text.ends_with(quote) {
            return Some(None);
        }
        let quoted = Quoted {
            value: text.to_owned(),
        };
        Some(match self {
            Self::Written => quoted.unescape().ok(),
            // The server's printer escapes a `"` and nothing else, which is how its parser
            // reads the literal of a `@regex`.
            Self::Printed => quoted.unescape_regex().ok(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_printed_string_escapes_a_quote_only_and_a_written_one_everything() {
        // The value `a\b"c`, then a line break, in each spelling.
        let written = Dialect::Written.literal(r#""a\\b\"c\n""#);
        let printed = Dialect::Printed.literal("\"a\\b\\\"c\n\"");
        assert_eq!(written, r#""a\\b\"c\n""#);
        assert_eq!(printed, written);
        assert_eq!(
            Dialect::Printed.string(r#""x\\y""#),
            Some(Some(r"x\\y".to_owned()))
        );
        assert_eq!(
            Dialect::Written.string(r#""x\\y""#),
            Some(Some(r"x\y".to_owned()))
        );
    }

    #[test]
    fn a_written_string_in_single_quotes_or_with_a_unicode_escape_is_the_same_value() {
        assert_eq!(Dialect::Written.literal("'it\\'s'"), r#""it's""#);
        assert_eq!(Dialect::Written.literal(r#""\u00e9""#), "\"é\"");
        assert_eq!(Dialect::Printed.literal("\"é☃\""), "\"é☃\"");
    }

    #[test]
    fn a_string_whose_escapes_cannot_be_read_is_kept() {
        assert_eq!(Dialect::Written.string(r#""a\qb""#), Some(None));
        assert_eq!(Dialect::Written.literal(r#""a\qb""#), r#""a\qb""#);
        assert_eq!(Dialect::Written.string("\""), Some(None));
        assert_eq!(Dialect::Written.string("3"), None);
    }

    #[test]
    fn a_value_that_is_no_string_is_spelled_as_the_server_prints_it_in_either_dialect() {
        for dialect in [Dialect::Written, Dialect::Printed] {
            assert_eq!(dialect.literal("1e3"), "1000.0");
            assert_eq!(dialect.literal("PT90S"), "PT1M30S");
            assert_eq!(
                dialect.literal("2024-01-02T03:04 Europe/London"),
                "2024-01-02T03:04:00.000000000 Europe/London"
            );
        }
    }

    #[test]
    fn a_literal_the_server_refuses_is_kept_as_it_is() {
        assert_eq!(Dialect::Written.literal("2024-02-30"), "2024-02-30");
        assert_eq!(Dialect::Written.literal("not a literal"), "not a literal");
    }
}
