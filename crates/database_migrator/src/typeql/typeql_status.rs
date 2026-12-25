//! [`TypeqlStatus`]: where every TypeDB migration stands.

use std::collections::BTreeMap;
use std::fmt;

use fundamental_typeql::migration::{AppliedMigration, MigrationFile};

use super::TypeqlStatusEntry;

/// Every TypeDB migration the files or the database's ledger know, by name, in order.
///
/// Displayed one per line, as `fun migrate status` prints it:
///
/// ```text
///   0001_init       applied 2026-12-25 10:03  3f2a9c1e07b4
///   0002_nickname   pending
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TypeqlStatus {
    entries: Vec<TypeqlStatusEntry>,
}

impl TypeqlStatus {
    /// The status of `files` in a database whose ledger holds `applied`.
    #[must_use]
    pub fn of(files: &[MigrationFile], applied: &[AppliedMigration]) -> Self {
        let mut by_name: BTreeMap<&str, (Option<&MigrationFile>, Option<&AppliedMigration>)> =
            BTreeMap::new();
        for file in files {
            by_name.entry(file.name()).or_default().0 = Some(file);
        }
        for record in applied {
            by_name.entry(record.name()).or_default().1 = Some(record);
        }
        let entries = by_name
            .into_iter()
            .filter_map(|(name, pair)| entry(name, pair))
            .collect();
        Self { entries }
    }

    /// Every migration, in name order: the order they are applied in.
    #[must_use]
    pub fn entries(&self) -> &[TypeqlStatusEntry] {
        &self.entries
    }

    /// The names of the files the database has not run, in order.
    #[must_use]
    pub fn pending(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|entry| entry.is_pending())
            .map(TypeqlStatusEntry::name)
            .collect()
    }
}

/// The entry for `name`, from its file and its ledger row; one of the two is always there.
fn entry(
    name: &str,
    pair: (Option<&MigrationFile>, Option<&AppliedMigration>),
) -> Option<TypeqlStatusEntry> {
    let name = name.to_owned();
    match pair {
        (Some(file), Some(record)) if file.checksum() != record.checksum() => {
            Some(TypeqlStatusEntry::Changed {
                name,
                checksum: record.checksum().to_owned(),
                found: file.checksum().to_owned(),
                applied_at: record.applied_at(),
            })
        }
        (file, Some(record)) => Some(TypeqlStatusEntry::Applied {
            name,
            checksum: record.checksum().to_owned(),
            applied_at: record.applied_at(),
            on_disk: file.is_some(),
        }),
        (Some(_), None) => Some(TypeqlStatusEntry::Pending { name }),
        (None, None) => None,
    }
}

impl fmt::Display for TypeqlStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.entries.is_empty() {
            return writeln!(f, "  no migrations");
        }
        let width = self
            .entries
            .iter()
            .map(|entry| entry.name().len())
            .max()
            .unwrap_or(0);
        for entry in &self.entries {
            entry.write(f, width)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use fundamental_typeql::migration::MigrationFile;

    use super::TypeqlStatus;

    fn file(name: &str) -> MigrationFile {
        MigrationFile::new(name, "define attribute nick, value string;").expect("a migration")
    }

    #[test]
    fn a_database_with_no_ledger_has_every_file_pending_in_name_order() {
        let status = TypeqlStatus::of(&[file("0002_nickname"), file("0001_init")], &[]);

        assert_eq!(status.pending(), ["0001_init", "0002_nickname"]);
        assert_eq!(
            status.to_string(),
            "  0001_init       pending\n  0002_nickname   pending\n"
        );
    }

    #[test]
    fn no_file_and_no_ledger_row_is_said_not_left_blank() {
        let status = TypeqlStatus::of(&[], &[]);

        assert!(status.entries().is_empty());
        assert_eq!(status.to_string(), "  no migrations\n");
    }
}
