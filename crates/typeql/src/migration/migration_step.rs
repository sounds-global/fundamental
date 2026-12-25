//! [`MigrationStep`]: one schema query of a migration, and how safe it is to run.

use std::fmt;

use fundamental_db::migration::SafetyTier;

/// One step of a migration: a single TypeQL schema query, classified.
///
/// The tiers are the ones SQL migrations use:
///
/// - [`Safe`](SafetyTier::Safe): additive, or loosening. It cannot fail for the data stored.
/// - [`Review`](SafetyTier::Review): it may be refused for the data stored (a tightened
///   cardinality, a new `@unique`, a constraint existing values break, removing a `plays`
///   still played), or it changes what queries must say (a rename). When the server refuses
///   it, the whole migration is rolled back.
/// - [`Destructive`](SafetyTier::Destructive): it removes a type, an ownership or a role.
///   TypeDB refuses while instances exist, so the data is deleted first, by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationStep {
    statement: String,
    safety: SafetyTier,
}

impl MigrationStep {
    /// A step that cannot fail for the data stored.
    pub(crate) const fn safe(statement: String) -> Self {
        Self {
            statement,
            safety: SafetyTier::Safe,
        }
    }

    /// A step the stored data may refuse.
    pub(crate) const fn review(statement: String) -> Self {
        Self {
            statement,
            safety: SafetyTier::Review,
        }
    }

    /// A step that removes something.
    pub(crate) const fn destructive(statement: String) -> Self {
        Self {
            statement,
            safety: SafetyTier::Destructive,
        }
    }

    /// The schema query, ending in `;`.
    #[must_use]
    pub fn statement(&self) -> &str {
        &self.statement
    }

    /// How safe the step is to run on a database that holds data.
    #[must_use]
    pub const fn safety(&self) -> SafetyTier {
        self.safety
    }
}

impl fmt::Display for MigrationStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.statement)
    }
}
