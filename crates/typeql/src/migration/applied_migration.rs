//! [`AppliedMigration`]: one row of the migration ledger.

use chrono::{DateTime, FixedOffset};

/// A migration the database ran, as its ledger records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedMigration {
    pub(crate) name: String,
    pub(crate) checksum: String,
    pub(crate) applied_at: DateTime<FixedOffset>,
}

impl AppliedMigration {
    /// The migration's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The checksum of the file as it was applied.
    #[must_use]
    pub fn checksum(&self) -> &str {
        &self.checksum
    }

    /// When its transaction was written.
    #[must_use]
    pub const fn applied_at(&self) -> DateTime<FixedOffset> {
        self.applied_at
    }
}
