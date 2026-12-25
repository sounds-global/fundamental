//! [`EnvelopeGuard`]: the statement of a migration that refuses it while a value is still
//! ciphertext.

use std::fmt;

use fundamental_core::model::typeql::{SealedField, StringLiteral, Value};

use crate::{Concept, Row};

/// What the statement starts with, before the attribute type's label.
const BEFORE: &str = "match $sealed isa ";

/// What the statement ends with, after the pattern of an envelope.
const AFTER: &str = "; reduce $still_sealed = count;";

/// The variable the statement counts into.
const COUNT: &str = "still_sealed";

/// The check a migration makes before it takes the marker of a transition from an attribute
/// type that is to hold plain values: that no value stored under it is still an envelope.
///
/// TypeDB checks a `@regex` it is given against what is stored, and checks nothing when one
/// is taken away. So the generator writes this read query before the `undefine`, and the
/// migrator, which runs both in one schema transaction, refuses the migration when the query
/// counts anything. Run by hand, it prints that count.
///
/// ```text
/// match $sealed isa patient-diagnosis; $sealed like "<the pattern of an envelope>"; reduce $still_sealed = count;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EnvelopeGuard<'a> {
    label: &'a str,
}

impl<'a> EnvelopeGuard<'a> {
    /// The guard of the attribute type labelled `label`.
    pub(crate) const fn of(label: &'a str) -> Self {
        Self { label }
    }

    /// The guard `statement` is, when it is one, however its white space is laid out.
    pub(crate) fn read(statement: &'a str) -> Option<Self> {
        // The label is the fourth word: `match $sealed isa <label>;`.
        let label = statement.split_whitespace().nth(3)?.strip_suffix(';')?;
        let guard = Self::of(label);
        let written = guard.to_string();
        statement
            .split_whitespace()
            .eq(written.split_whitespace())
            .then_some(guard)
    }

    /// How many envelopes `rows`, the statement's answer, counted; `None` when they are not
    /// the answer of a guard.
    pub(crate) fn counted(rows: &[Row]) -> Option<u64> {
        match rows.first()?.get(COUNT)? {
            Concept::Value(Value::Integer(count)) => u64::try_from(*count).ok(),
            _ => None,
        }
    }

    /// The label of the attribute type whose values are checked.
    pub(crate) const fn label(&self) -> &'a str {
        self.label
    }
}

impl fmt::Display for EnvelopeGuard<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let envelope = StringLiteral(SealedField::ENVELOPE);
        write!(f, "{BEFORE}{}; $sealed like {envelope}{AFTER}", self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_is_a_read_query_that_counts_the_envelopes_under_its_attribute() {
        let guard = EnvelopeGuard::of("patient-diagnosis").to_string();
        assert_eq!(
            guard,
            "match $sealed isa patient-diagnosis; \
             $sealed like \"^[{]\\\"ciphertext\\\":\\\"[A-Za-z0-9+/]+={0,2}\\\",\\\"key_id\\\":\\\"\"; \
             reduce $still_sealed = count;"
        );
        typeql::parse_query(&guard).expect("a query TypeQL reads");
    }

    #[test]
    fn a_guard_is_read_back_however_it_is_laid_out() {
        let guard = EnvelopeGuard::of("patient-diagnosis").to_string();
        let read = EnvelopeGuard::read(&guard).expect("a guard");
        assert_eq!(read.label(), "patient-diagnosis");
        let laid_out = guard.replace("; ", ";\n    ");
        assert_eq!(
            EnvelopeGuard::read(&laid_out).map(|guard| guard.label()),
            Some("patient-diagnosis")
        );
    }

    #[test]
    fn any_other_statement_is_no_guard() {
        for statement in [
            "undefine @regex from patient-diagnosis value string;",
            "match $sealed isa patient-diagnosis; reduce $still_sealed = count;",
            "match $sealed isa patient-diagnosis; $sealed like \"^a\"; reduce $still_sealed = count;",
            "match $p isa patient; reduce $c = count;",
        ] {
            assert_eq!(EnvelopeGuard::read(statement), None, "{statement}");
        }
    }
}
