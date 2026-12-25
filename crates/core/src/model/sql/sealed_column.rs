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

    /// What the name of the check starts with that a column carries while it is being sealed
    /// where it is (`#[model(sealing)]`). Every value passes the check: it is there to say,
    /// in the schema, that the column holds plain values and envelopes at once.
    pub const SEALING_PREFIX: &'static str = "fundamental_sealing_";

    /// What the name of the check starts with that a column carries while it is being
    /// unsealed where it is (`#[model(unsealing)]`), which every value passes too.
    pub const UNSEALING_PREFIX: &'static str = "fundamental_unsealing_";

    /// The pattern of the sealing check. Every text matches it: its first branch is the start
    /// of any text, and its second only says what the check is there for.
    pub const SEALING_PATTERN: &'static str = "^|fundamental-sealing";

    /// The pattern of the unsealing check, which every text matches too.
    pub const UNSEALING_PATTERN: &'static str = "^|fundamental-unsealing";

    /// The longest name an encrypted column, or one in transition, can have, in bytes: the
    /// engine cuts a constraint's name at 63, and a marker cut short would not be found again.
    pub const LONGEST_COLUMN: usize = 63 - Self::UNSEALING_PREFIX.len();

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

    /// Whether the check `name` is one the framework owns: a marker, the check of a column
    /// in transition, or that of a table whose binding is changing
    /// ([`Rebinding`](super::Rebinding)). No model declares or retires one.
    #[must_use]
    pub fn reserves(name: &str) -> bool {
        [
            Self::PREFIX,
            Self::SEALING_PREFIX,
            Self::UNSEALING_PREFIX,
            super::Rebinding::PREFIX,
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
    }

    /// The name of the check the column carries while it is being sealed where it is.
    #[must_use]
    pub fn sealing_name(&self) -> String {
        format!("{}{}", Self::SEALING_PREFIX, self.column)
    }

    /// The condition of the sealing check, which every value passes.
    #[must_use]
    pub fn sealing_expression(&self) -> String {
        format!("{} ~ '{}'", self.column, Self::SEALING_PATTERN)
    }

    /// The name of the check the column carries while it is being unsealed where it is.
    #[must_use]
    pub fn unsealing_name(&self) -> String {
        format!("{}{}", Self::UNSEALING_PREFIX, self.column)
    }

    /// The condition of the unsealing check, which every value passes.
    #[must_use]
    pub fn unsealing_expression(&self) -> String {
        format!("{} ~ '{}'", self.column, Self::UNSEALING_PATTERN)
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
        assert_eq!(SealedColumn::new(&column).unsealing_name().len(), 63);
        assert!(SealedColumn::new(&column).check_name().len() < 63);
    }

    #[test]
    fn a_column_in_transition_carries_a_check_that_names_its_state() {
        let email = SealedColumn::new("email");
        assert_eq!(email.sealing_name(), "fundamental_sealing_email");
        assert_eq!(
            email.sealing_expression(),
            "email ~ '^|fundamental-sealing'"
        );
        assert_eq!(email.unsealing_name(), "fundamental_unsealing_email");
        assert_eq!(
            email.unsealing_expression(),
            "email ~ '^|fundamental-unsealing'"
        );
        for name in [
            email.check_name(),
            email.sealing_name(),
            email.unsealing_name(),
        ] {
            assert!(SealedColumn::reserves(&name), "{name}");
        }
        assert!(!SealedColumn::reserves("accounts_email"));
        assert_eq!(SealedColumn::of_check(&email.sealing_name()), None);
    }
}
