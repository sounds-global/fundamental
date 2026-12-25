//! [`SealGuard`]: what must be true of a table's stored values before a step is recorded.

use std::slice;

use fundamental_core::model::is_envelope;
use fundamental_core::model::sql::Rebinding;

use super::SealRefusal;

/// A count a migrator makes over a table's stored values before it records a
/// [`SealStep`](super::SealStep): the step is refused while the count is not zero.
///
/// A guard is what the statement `MIGRATE_026`, `MIGRATE_027` or `MIGRATE_029` counts in a
/// generated SQL migration, for a store that cannot count it itself: the migrator reads the
/// guard's [`columns`](Self::columns) of every row and asks [`counts`](Self::counts) of each.
/// Nothing is decrypted, so it needs no key.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SealGuard {
    /// The table has no record yet and declares `column` encrypted: no stored value may be
    /// anything but an envelope.
    Adopted {
        /// The column.
        column: String,
    },
    /// The sealing of `column` in place ends: no stored value may still be plain.
    StillPlain {
        /// The column.
        column: String,
    },
    /// The unsealing of `column` in place ends: no stored value may still be an envelope.
    StillSealed {
        /// The column.
        column: String,
    },
    /// The rebinding to the binding `id` ends: no envelope in `columns` may lack its mark.
    StillBound {
        /// The id of the binding the rows moved to.
        id: String,
        /// The columns that hold envelopes.
        columns: Vec<String>,
    },
}

impl SealGuard {
    /// The columns the guard reads of every row.
    #[must_use]
    pub fn columns(&self) -> &[String] {
        match self {
            Self::Adopted { column }
            | Self::StillPlain { column }
            | Self::StillSealed { column } => slice::from_ref(column),
            Self::StillBound { columns, .. } => columns,
        }
    }

    /// Whether a row counts, given what it stores in each of [`columns`](Self::columns), in
    /// that order, `None` for a null.
    #[must_use]
    pub fn counts(&self, stored: &[Option<&str>]) -> bool {
        let mut values = stored.iter().flatten();
        match self {
            Self::Adopted { .. } | Self::StillPlain { .. } => {
                values.any(|value| !is_envelope(value))
            }
            Self::StillSealed { .. } => values.any(|value| is_envelope(value)),
            Self::StillBound { id, .. } => {
                let mark = Rebinding::suffix(id);
                values.any(|value| is_envelope(value) && !value.ends_with(&mark))
            }
        }
    }

    /// What refuses the step when `remaining` rows of `table` count.
    #[must_use]
    pub fn refusal(&self, table: &str, remaining: u64) -> SealRefusal {
        let table = table.to_owned();
        match self {
            Self::Adopted { column } => SealRefusal::NotCiphertext {
                table,
                column: column.clone(),
                remaining,
            },
            Self::StillPlain { column } => SealRefusal::StillPlain {
                table,
                column: column.clone(),
                remaining,
            },
            Self::StillSealed { column } => SealRefusal::StillSealed {
                table,
                column: column.clone(),
                remaining,
            },
            Self::StillBound { .. } => SealRefusal::StillBound { table, remaining },
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_core::model::sql::Rebinding;

    use super::SealGuard;

    const ENVELOPE: &str = r#"{"ciphertext":"QUJD","key_id":"pii","key_version":1}"#;

    fn column() -> String {
        "email".to_owned()
    }

    #[test]
    fn a_plain_value_counts_while_a_column_is_to_hold_envelopes_only() {
        for guard in [
            SealGuard::Adopted { column: column() },
            SealGuard::StillPlain { column: column() },
        ] {
            assert_eq!(guard.columns(), ["email"]);
            assert!(guard.counts(&[Some("ada@example.com")]));
            assert!(!guard.counts(&[Some(ENVELOPE)]));
            assert!(!guard.counts(&[None]), "a null is no value");
        }
    }

    #[test]
    fn an_envelope_counts_while_a_column_is_to_hold_plain_values_only() {
        let guard = SealGuard::StillSealed { column: column() };
        assert!(guard.counts(&[Some(ENVELOPE)]));
        assert!(!guard.counts(&[Some("ada@example.com")]));
        assert!(!guard.counts(&[None]));
    }

    #[test]
    fn an_envelope_without_the_mark_counts_while_a_rebinding_ends() {
        let id = Rebinding::id("members", &["id"]);
        let guard = SealGuard::StillBound {
            id: id.clone(),
            columns: vec![column(), "phone".to_owned()],
        };
        let marked = format!(
            "{}{}",
            ENVELOPE.trim_end_matches('}'),
            Rebinding::suffix(&id)
        );
        assert_eq!(guard.columns().len(), 2);
        assert!(guard.counts(&[Some(&marked), Some(ENVELOPE)]));
        assert!(!guard.counts(&[Some(&marked), None]));
        assert!(
            !guard.counts(&[Some("plain"), None]),
            "no envelope, no binding"
        );
    }

    #[test]
    fn each_guard_refuses_with_the_code_of_what_it_counted() {
        let codes: Vec<&str> = [
            SealGuard::Adopted { column: column() },
            SealGuard::StillPlain { column: column() },
            SealGuard::StillSealed { column: column() },
            SealGuard::StillBound {
                id: String::new(),
                columns: Vec::new(),
            },
        ]
        .iter()
        .map(|guard| guard.refusal("members", 3).error_code())
        .collect();
        assert_eq!(
            codes,
            ["MIGRATE_035", "MIGRATE_031", "MIGRATE_032", "MIGRATE_034"]
        );
    }
}
