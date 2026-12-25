//! [`TypeqlStatusEntry`]: where one TypeDB migration stands.

use std::fmt;

use chrono::{DateTime, FixedOffset, Utc};

/// How many characters of a checksum a status line shows.
const SHOWN: usize = 12;

/// One TypeDB migration, as the files and the database's ledger have it between them.
///
/// There is no failed or running state: a file's statements and its ledger row commit in one
/// transaction, so a migration is applied whole or not at all.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TypeqlStatusEntry {
    /// The database ran it, and the file is as it was then (or is not here to compare).
    Applied {
        /// The migration's name.
        name: String,
        /// The checksum recorded when it was applied.
        checksum: String,
        /// When its transaction was written.
        applied_at: DateTime<FixedOffset>,
        /// Whether a file of this name is on disk. A database a newer build migrated has rows
        /// this build has no file for.
        on_disk: bool,
    },
    /// The database ran it, and the file has been edited since: `apply` refuses until the file
    /// is as it was, since a file a database may have run never changes.
    Changed {
        /// The migration's name.
        name: String,
        /// The checksum recorded when it was applied.
        checksum: String,
        /// The checksum of the file now.
        found: String,
        /// When its transaction was written.
        applied_at: DateTime<FixedOffset>,
    },
    /// A file the database has not run.
    Pending {
        /// The migration's name.
        name: String,
    },
}

impl TypeqlStatusEntry {
    /// The migration's name: its file's name without `.up.tql`.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Applied { name, .. } | Self::Changed { name, .. } | Self::Pending { name } => {
                name
            }
        }
    }

    /// Whether the database has not run it.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        matches!(self, Self::Pending { .. })
    }

    /// The checksum the ledger recorded, and when: `None` while it is pending.
    #[must_use]
    pub fn applied(&self) -> Option<(&str, DateTime<FixedOffset>)> {
        match self {
            Self::Applied {
                checksum,
                applied_at,
                ..
            }
            | Self::Changed {
                checksum,
                applied_at,
                ..
            } => Some((checksum, *applied_at)),
            Self::Pending { .. } => None,
        }
    }

    /// Writes the entry's line, its name padded to `width`.
    pub(crate) fn write(&self, f: &mut fmt::Formatter<'_>, width: usize) -> fmt::Result {
        let name = self.name();
        match self {
            Self::Applied {
                checksum,
                applied_at,
                on_disk,
                ..
            } => {
                write!(
                    f,
                    "  {name:<width$}   applied {}  {}",
                    minute(applied_at),
                    short(checksum)
                )?;
                if !on_disk {
                    write!(f, ", and no file of that name is here")?;
                }
                writeln!(f)
            }
            Self::Changed {
                checksum,
                found,
                applied_at,
                ..
            } => writeln!(
                f,
                "  {name:<width$}   applied {}  {}, and the file changed since (now {})",
                minute(applied_at),
                short(checksum),
                short(found)
            ),
            Self::Pending { .. } => writeln!(f, "  {name:<width$}   pending"),
        }
    }
}

/// The start of `checksum`, enough to tell two apart.
fn short(checksum: &str) -> &str {
    checksum.get(..SHOWN).unwrap_or(checksum)
}

/// `at` in UTC, to the minute.
fn minute(at: &DateTime<FixedOffset>) -> String {
    at.with_timezone(&Utc).format("%Y-%m-%d %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::TypeqlStatusEntry;

    #[test]
    fn a_pending_entry_has_no_checksum_or_time() {
        let entry = TypeqlStatusEntry::Pending {
            name: "0002_nickname".to_owned(),
        };
        assert!(entry.is_pending());
        assert_eq!(entry.name(), "0002_nickname");
        assert_eq!(entry.applied(), None);
    }

    #[test]
    fn an_applied_entry_keeps_the_whole_checksum_and_its_time() {
        let at = DateTime::parse_from_rfc3339("2026-12-25T10:03:27+01:00").expect("a time");
        let entry = TypeqlStatusEntry::Applied {
            name: "0001_init".to_owned(),
            checksum: "ab".repeat(32),
            applied_at: at,
            on_disk: true,
        };
        assert!(!entry.is_pending());
        assert_eq!(entry.applied(), Some(("ab".repeat(32).as_str(), at)));
    }
}
