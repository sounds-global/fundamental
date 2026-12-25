//! [`TypeqlCheck`]: what `fun migrate check` found in a TypeDB database.

use fundamental_typeql::migration::{MigrationStep, SafetyTier};

/// The result of checking a TypeDB database against the migration files and the models.
///
/// Unapplied files are exact and refuse the check; drift is reported and never fails it, as
/// [`MigrationCheck`](crate::MigrationCheck) has it for the table engines.
#[derive(Debug, Clone, Default)]
pub struct TypeqlCheck {
    /// Migration files with no row in the database's ledger, in application order.
    pub unapplied: Vec<String>,
    /// The statements that would turn the schema the database holds into the models'. Empty
    /// when the database is what the models declare.
    pub drift: Vec<MigrationStep>,
}

impl TypeqlCheck {
    /// Whether a file on disk has not been applied.
    #[must_use]
    pub fn has_unapplied(&self) -> bool {
        !self.unapplied.is_empty()
    }

    /// A human-readable summary: the unapplied files by name, then each drift statement on a
    /// line of its own, with its safety tier when it is not safe.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut out = if self.unapplied.is_empty() {
            "every migration on disk is applied".to_owned()
        } else {
            format!(
                "{} migration(s) on disk are not applied: {}",
                self.unapplied.len(),
                self.unapplied.join(", ")
            )
        };
        if self.drift.is_empty() {
            out.push_str("; the database's schema is what the models declare");
            return out;
        }
        out.push_str(&format!(
            "; {} drift finding(s), the statements that would make the database's schema the \
             models':",
            self.drift.len()
        ));
        for step in &self.drift {
            out.push_str("\n  ");
            out.push_str(step.statement());
            match step.safety() {
                SafetyTier::Safe => {}
                tier => out.push_str(&format!("  # {tier}")),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::TypeqlCheck;

    #[test]
    fn a_clean_check_says_the_schema_is_the_models() {
        let check = TypeqlCheck::default();

        assert!(!check.has_unapplied());
        assert_eq!(
            check.summary(),
            "every migration on disk is applied; the database's schema is what the models declare"
        );
    }

    #[test]
    fn unapplied_migrations_are_named() {
        let check = TypeqlCheck {
            unapplied: vec!["0002_nickname".to_owned()],
            drift: Vec::new(),
        };

        assert!(check.has_unapplied());
        assert!(
            check
                .summary()
                .starts_with("1 migration(s) on disk are not applied: 0002_nickname"),
            "{}",
            check.summary()
        );
    }
}
