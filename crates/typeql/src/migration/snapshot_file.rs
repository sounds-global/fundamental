//! [`SnapshotFile`]: the recorded schema the migration files produce.

use super::{SchemaModel, TypeqlMigrationError};

/// What a git merge leaves in a file both sides changed.
const CONFLICT_MARKER: &str = "<<<<<<<";

const HEADER: &str =
    "# The TypeDB schema after the last migration. Written by `fun migrate generate`; do not edit.";

const PARENT: &str = "# parent: ";

/// `migrations/schema.tql`: the schema after the last migration file, and that file's
/// checksum, so the next migration is generated without a database.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SnapshotFile {
    /// The checksum of the last migration file; `None` before the first.
    pub(crate) parent: Option<String>,
    /// The schema the files produce.
    pub(crate) model: SchemaModel,
}

impl SnapshotFile {
    /// The snapshot `text` holds.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::Stale`] for a file a merge left conflicted, and
    /// [`TypeqlMigrationError::Unparsable`] when its schema cannot be read.
    pub(crate) fn read(text: &str) -> Result<Self, TypeqlMigrationError> {
        if text.contains(CONFLICT_MARKER) {
            return Err(TypeqlMigrationError::Stale {
                reason: "it holds a merge conflict".to_owned(),
            });
        }
        let parent = text
            .lines()
            .find_map(|line| line.strip_prefix(PARENT))
            .map(str::trim)
            .filter(|parent| *parent != "none")
            .map(str::to_owned);
        Ok(Self {
            parent,
            model: SchemaModel::parse(text)?,
        })
    }

    /// The file's text.
    pub(crate) fn written(&self) -> String {
        let parent = self.parent.as_deref().unwrap_or("none");
        format!("{HEADER}\n{PARENT}{parent}\n\n{}", self.model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_is_read_back_as_it_was_written() {
        let snapshot = SnapshotFile {
            parent: Some("abc123".to_owned()),
            model: SchemaModel::parse("define attribute name, value string;").expect("parsed"),
        };
        let text = snapshot.written();
        assert!(text.contains("# parent: abc123\n"), "{text}");
        assert_eq!(SnapshotFile::read(&text).expect("read"), snapshot);
    }

    #[test]
    fn the_first_snapshot_has_no_parent() {
        let text = SnapshotFile::default().written();
        assert!(text.ends_with("# parent: none\n\n"), "{text:?}");
        assert_eq!(
            SnapshotFile::read(&text).expect("read"),
            SnapshotFile::default()
        );
    }

    #[test]
    fn a_conflicted_snapshot_is_stale() {
        let refused = SnapshotFile::read("<<<<<<< HEAD\n# parent: a\n").expect_err("refused");
        assert!(
            matches!(refused, TypeqlMigrationError::Stale { .. }),
            "{refused:?}"
        );
    }
}
