//! [`SealRecord`]: what a table's encrypted columns hold and are sealed to, as a store whose
//! catalog cannot say it records it.

use std::collections::{BTreeMap, BTreeSet};

use fundamental_core::model::sql::Rebinding;
use serde::de::Error as _;
use serde::{Deserialize, Serialize};

use crate::migration::{StoredAs, TableSchema};

/// What the encrypted columns of one table hold, and what their ciphertexts are sealed to.
///
/// On YSQL the table's own checks say it (`fundamental_sealed_<column>` and the others), so
/// the catalog is the record. A store with no check constraint and no table metadata of its
/// own (YCQL) has nowhere to keep it, so the migrator keeps one of these per table in a table
/// it owns, written when the models are migrated and compared at the next run
/// ([`SealStep`](super::SealStep)). The record says:
///
/// - each column that holds envelopes, all or some ([`StoredAs`]); a column it does not name
///   is plain;
/// - the bound columns every ciphertext of the table is sealed to, when it has an encrypted
///   column;
/// - while the table is rebinding, the id of the binding its rows are moving to and the
///   columns they were sealed to before.
///
/// ```
/// use fundamental_db::migration::{SealRecord, StoredAs, TableSchema};
///
/// let mut members = TableSchema::new("members");
/// members.seal_column("email");
/// members.bind(&["id", "tenant"]);
///
/// let record = SealRecord::of(&members);
/// assert_eq!(record.stored_as("email"), StoredAs::Sealed);
/// assert_eq!(record.stored_as("tenant"), StoredAs::Plain);
/// assert_eq!(SealRecord::from_text(&record.to_text()).ok(), Some(record));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SealRecord {
    columns: BTreeMap<String, StoredAs>,
    bound: Option<BTreeSet<String>>,
    rebinding: Option<String>,
    bound_before: Option<BTreeSet<String>>,
}

/// A record as it is stored: one JSON object, its members in one order.
#[derive(Serialize, Deserialize)]
struct Stored {
    columns: BTreeMap<String, String>,
    bound: Option<BTreeSet<String>>,
    rebinding: Option<String>,
    bound_before: Option<BTreeSet<String>>,
}

impl SealRecord {
    /// What the model behind `table` declares: the columns its framework checks name, and
    /// what it binds.
    #[must_use]
    pub fn of(table: &TableSchema) -> Self {
        let checks = table.check_constraints.keys();
        let columns = checks
            .clone()
            .filter_map(|check| StoredAs::of_check(check))
            .map(|(stored, column)| (column.to_owned(), stored))
            .collect();
        let rebinding = checks
            .filter_map(|check| Rebinding::of_check(check))
            .map(str::to_owned)
            .next();
        Self {
            columns,
            bound: table.bound.clone(),
            bound_before: rebinding.as_ref().and(table.bound_before.clone()),
            rebinding,
        }
    }

    /// What `column` holds; plain for a column the record does not name.
    #[must_use]
    pub fn stored_as(&self, column: &str) -> StoredAs {
        self.columns.get(column).copied().unwrap_or(StoredAs::Plain)
    }

    /// The columns that hold envelopes, all or some, each with what it holds.
    pub fn columns(&self) -> impl Iterator<Item = (&str, StoredAs)> {
        self.columns
            .iter()
            .map(|(column, stored)| (column.as_str(), *stored))
    }

    /// The bound columns every ciphertext of the table is sealed to; none for a table with
    /// no encrypted column.
    #[must_use]
    pub const fn bound(&self) -> Option<&BTreeSet<String>> {
        self.bound.as_ref()
    }

    /// The id of the binding the rows are moving to, while the table is rebinding.
    #[must_use]
    pub fn rebinding(&self) -> Option<&str> {
        self.rebinding.as_deref()
    }

    /// The columns the rows were sealed to before, while the table is rebinding.
    #[must_use]
    pub const fn bound_before(&self) -> Option<&BTreeSet<String>> {
        self.bound_before.as_ref()
    }

    /// The record as it is stored: the same text for the same record, so a conditional write
    /// can name the one it replaces.
    #[must_use]
    pub fn to_text(&self) -> String {
        let word = |stored: &StoredAs| match stored {
            StoredAs::Plain => "plain",
            StoredAs::Sealing => "sealing",
            StoredAs::Sealed => "sealed",
            StoredAs::Unsealing => "unsealing",
        };
        let stored = Stored {
            columns: self
                .columns
                .iter()
                .map(|(column, stored)| (column.clone(), word(stored).to_owned()))
                .collect(),
            bound: self.bound.clone(),
            rebinding: self.rebinding.clone(),
            bound_before: self.bound_before.clone(),
        };
        serde_json::to_string(&stored).unwrap_or_default()
    }

    /// Reads a record [`to_text`](Self::to_text) wrote.
    ///
    /// # Errors
    ///
    /// The text is not a record: it was not written by this, or was edited since.
    pub fn from_text(text: &str) -> Result<Self, serde_json::Error> {
        let stored: Stored = serde_json::from_str(text)?;
        let columns = stored
            .columns
            .into_iter()
            .map(|(column, word)| {
                let stored = match word.as_str() {
                    "sealing" => StoredAs::Sealing,
                    "sealed" => StoredAs::Sealed,
                    "unsealing" => StoredAs::Unsealing,
                    other => {
                        return Err(serde_json::Error::custom(format!(
                            "`{other}` is not what a column holds"
                        )));
                    }
                };
                Ok((column, stored))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            columns,
            bound: stored.bound,
            rebinding: stored.rebinding,
            bound_before: stored.bound_before,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::SealRecord;
    use crate::migration::{StoredAs, TableSchema};

    fn members() -> TableSchema {
        let mut table = TableSchema::new("members");
        table.seal_column("email");
        table.store_as("phone", StoredAs::Sealing);
        table.bind(&["id", "tenant"]);
        table
    }

    #[test]
    fn a_record_says_what_each_column_holds_and_what_the_table_binds() {
        let record = SealRecord::of(&members());
        assert_eq!(record.stored_as("email"), StoredAs::Sealed);
        assert_eq!(record.stored_as("phone"), StoredAs::Sealing);
        assert_eq!(record.stored_as("tenant"), StoredAs::Plain);
        let bound: Vec<&str> = record
            .bound()
            .expect("bound")
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(bound, ["id", "tenant"]);
        assert_eq!(record.rebinding(), None);
    }

    #[test]
    fn a_table_with_no_encrypted_column_has_an_empty_record() {
        let record = SealRecord::of(&TableSchema::new("widgets"));
        assert_eq!(record, SealRecord::default());
        assert_eq!(record.columns().count(), 0);
    }

    #[test]
    fn a_rebinding_table_records_where_its_rows_are_moving_and_from_what() {
        let mut table = members();
        table.rebind_from(&["id", "tenant", "region"]);
        let record = SealRecord::of(&table);
        assert_eq!(record.rebinding().map(str::len), Some(16));
        assert_eq!(record.bound_before().map(|before| before.len()), Some(3));
    }

    #[test]
    fn a_record_reads_back_as_it_was_written_and_writes_one_text() {
        let mut table = members();
        table.rebind_from(&["id"]);
        let record = SealRecord::of(&table);
        let text = record.to_text();
        assert_eq!(SealRecord::from_text(&text).expect("a record"), record);
        assert_eq!(SealRecord::of(&table).to_text(), text);
        assert!(
            text.starts_with(
                r#"{"columns":{"email":"sealed","phone":"sealing"},"bound":["id","tenant"],"#
            ),
            "{text}"
        );
    }

    #[test]
    fn a_text_that_is_no_record_is_refused() {
        assert!(SealRecord::from_text("").is_err());
        let edited =
            r#"{"columns":{"email":"hashed"},"bound":null,"rebinding":null,"bound_before":null}"#;
        let refused = SealRecord::from_text(edited).expect_err("refused");
        assert!(refused.to_string().contains("`hashed`"), "{refused}");
    }
}
