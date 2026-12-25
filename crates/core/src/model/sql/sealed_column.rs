//! [`SealedColumn`]: the marker of an encrypted YSQL column.

use alloc::format;
use alloc::string::String;

use crate::model::ENVELOPE_PATTERN;

/// An encrypted YSQL column, and the marker its table carries for it: a `CHECK` only the
/// envelope of a ciphertext passes, under a name the framework owns.
///
/// An encrypted column is `TEXT`, as a plain `String` one is. The marker is how a schema, its
/// snapshot and the database tell the two apart: the engine refuses plain text written into
/// the column, and refuses the marker itself while a stored value is no envelope. `NULL`
/// passes, so an `Option` of a secret stays nullable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SealedColumn<'a> {
    column: &'a str,
}

impl<'a> SealedColumn<'a> {
    /// What the name of every marker starts with; the column's name follows. No check a model
    /// declares may start with it.
    pub const PREFIX: &'static str = "fundamental_sealed_";

    /// The longest name an encrypted column can have, in bytes: the engine cuts a constraint's
    /// name at 63, and a marker cut short would not be found again.
    pub const LONGEST_COLUMN: usize = 63 - Self::PREFIX.len();

    /// The encrypted column `column`.
    #[must_use]
    pub const fn new(column: &'a str) -> Self {
        Self { column }
    }

    /// The column the check `name` marks, or `None` when `name` is no marker's.
    #[must_use]
    pub fn of_check(name: &'a str) -> Option<Self> {
        name.strip_prefix(Self::PREFIX)
            .filter(|column| !column.is_empty())
            .map(Self::new)
    }

    /// The column's name.
    #[must_use]
    pub const fn column(&self) -> &'a str {
        self.column
    }

    /// The marker's name: [`PREFIX`](Self::PREFIX), then the column's.
    #[must_use]
    pub fn check_name(&self) -> String {
        format!("{}{}", Self::PREFIX, self.column)
    }

    /// The marker's condition: the column matches [`ENVELOPE_PATTERN`].
    #[must_use]
    pub fn check_expression(&self) -> String {
        format!("{} ~ '{ENVELOPE_PATTERN}'", self.column)
    }

    /// The marker as a table or a column declares it: `CONSTRAINT <name> CHECK (<condition>)`.
    #[must_use]
    pub fn constraint(&self) -> String {
        format!(
            "CONSTRAINT {} CHECK ({})",
            self.check_name(),
            self.check_expression()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SealedColumn;
    use crate::model::ENVELOPE_PATTERN;

    #[test]
    fn a_marker_is_named_after_its_column_and_lets_only_an_envelope_in() {
        let token = SealedColumn::new("token");
        assert_eq!(token.check_name(), "fundamental_sealed_token");
        assert_eq!(
            token.constraint(),
            "CONSTRAINT fundamental_sealed_token CHECK (token ~ \
             '^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"')"
        );
    }

    #[test]
    fn the_pattern_is_written_whole_inside_one_sql_literal() {
        assert!(!ENVELOPE_PATTERN.contains('\''), "{ENVELOPE_PATTERN}");
        assert!(!ENVELOPE_PATTERN.contains('\\'), "{ENVELOPE_PATTERN}");
    }

    #[test]
    fn a_check_is_a_marker_only_under_the_reserved_prefix() {
        let marked = SealedColumn::of_check("fundamental_sealed_api_token");
        assert_eq!(marked.map(|marker| marker.column()), Some("api_token"));
        for other in ["accounts_token", "fundamental_sealed_", "sealed_token"] {
            assert_eq!(SealedColumn::of_check(other), None, "{other}");
        }
    }

    #[test]
    fn the_longest_column_s_marker_is_a_name_the_engine_keeps_whole() {
        let column = "c".repeat(SealedColumn::LONGEST_COLUMN);
        assert_eq!(SealedColumn::new(&column).check_name().len(), 63);
    }
}
