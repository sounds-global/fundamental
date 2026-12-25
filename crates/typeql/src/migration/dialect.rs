//! [`Dialect`]: which of TypeDB's two spellings of a literal a schema text is in.

use fundamental_core::model::typeql::StringLiteral;
use typeql::value::StringLiteral as Quoted;

/// How the literals of a schema text are spelled: TypeDB does not print a constraint's value
/// the way its parser reads one.
///
/// A [`literal`](Self::literal) read in either is the same text, so a schema read from a
/// snapshot, from the models and from the database compares equal when it is the same schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// Text the parser is to read: what the models, a snapshot and a migration hold. A string
    /// escapes `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, `\b`, `\f` and `\uXXXX`, and a number is
    /// spelled as the developer spelled it.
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
        let Some(value) = self.string(text) else {
            return printed(text);
        };
        value.map_or_else(
            || text.to_owned(),
            |value| StringLiteral(&value).to_string(),
        )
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

/// A literal that is no string, as the server prints the value: what [`Dialect::Printed`]
/// text already holds, and what a spelling of the developer's is turned into.
fn printed(text: &str) -> String {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !digits.starts_with(|first: char| first.is_ascii_digit()) {
        return duration(text);
    }
    if let Some(mantissa) = text.strip_suffix("dec") {
        return decimal(mantissa);
    }
    if digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return text
            .parse::<i64>()
            .map_or_else(|_| text.to_owned(), |whole| whole.to_string());
    }
    if text.as_bytes().get(10) == Some(&b'T') {
        return datetime(text);
    }
    match text.parse::<f64>() {
        Ok(double) if double.is_finite() && double.fract() == 0.0 => format!("{double}.0"),
        Ok(double) if double.is_finite() => double.to_string(),
        _ => text.to_owned(),
    }
}

/// `mantissa` followed by `dec`, with no leading zero and at least one fractional digit.
fn decimal(mantissa: &str) -> String {
    let (sign, digits) = match mantissa.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", mantissa),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    format!(
        "{sign}{}.{}dec",
        if whole.is_empty() { "0" } else { whole },
        if fraction.is_empty() { "0" } else { fraction }
    )
}

/// A date and time with nine fractional digits of its seconds, and `+00:00` for `Z`.
fn datetime(text: &str) -> String {
    let (date, rest) = text.split_at(11);
    let zone_at = rest.find(['Z', '+', '-', ' ']).unwrap_or(rest.len());
    let (time, zone) = rest.split_at(zone_at);
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let zone = if zone == "Z" { "+00:00" } else { zone };
    format!("{date}{clock}.{fraction:0<9}{zone}")
}

/// A duration with nine fractional digits of its seconds; any other literal as it is.
fn duration(text: &str) -> String {
    let seconds = text
        .strip_prefix('P')
        .and_then(|_| text.strip_suffix('S'))
        .and_then(|rest| rest.split_once('.'));
    match seconds {
        Some((before, fraction)) => format!("{before}.{fraction:0<9}S"),
        None => text.to_owned(),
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
    fn a_value_that_is_no_string_is_spelled_as_the_server_prints_it() {
        // Each pair is what was sent to TypeDB 3.15.0 and what its schema answered.
        let cases = [
            ("1.5", "1.5"),
            ("2.0", "2.0"),
            ("1e3", "1000.0"),
            ("0.10", "0.1"),
            ("-3.0", "-3.0"),
            ("1.50dec", "1.5dec"),
            ("2dec", "2.0dec"),
            ("007", "7"),
            ("-2", "-2"),
            ("true", "true"),
            ("2024-01-02", "2024-01-02"),
            ("2024-01-02T03:04:05", "2024-01-02T03:04:05.000000000"),
            ("2024-01-02T03:04:05.123", "2024-01-02T03:04:05.123000000"),
            (
                "2024-01-02T03:04:05+01:00",
                "2024-01-02T03:04:05.000000000+01:00",
            ),
            (
                "2024-01-02T03:04:05 Europe/London",
                "2024-01-02T03:04:05.000000000 Europe/London",
            ),
            (
                "2024-01-02T07:04:05Z",
                "2024-01-02T07:04:05.000000000+00:00",
            ),
            ("P1Y2M3DT4H5M6.789S", "P1Y2M3DT4H5M6.789000000S"),
            ("PT1H", "PT1H"),
        ];
        for (written, printed) in cases {
            assert_eq!(Dialect::Written.literal(written), printed, "{written}");
            assert_eq!(Dialect::Printed.literal(printed), printed, "{printed}");
        }
    }
}
