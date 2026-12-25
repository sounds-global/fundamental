//! The [`SchemaChange`] enum over every individual change type.

use fundamental_core::model::sql::SealedColumn;

use super::*;
use crate::migration::{SafetyTier, StoredAs};

/// A single schema change.
#[derive(Debug, Clone, PartialEq)]
pub enum SchemaChange {
    /// Create a new table.
    CreateTable(CreateTableChange),
    /// Drop an existing table.
    DropTable(DropTableChange),
    /// Rename a table.
    RenameTable(RenameTableChange),
    /// Add a column to a table.
    AddColumn(AddColumnChange),
    /// Drop a column from a table.
    DropColumn(DropColumnChange),
    /// Alter a column (type, nullability, default).
    AlterColumn(AlterColumnChange),
    /// Rename a column.
    RenameColumn(RenameColumnChange),
    /// Reorder columns in a table.
    ReorderColumns(ReorderColumnsChange),
    /// Create an index.
    CreateIndex(CreateIndexChange),
    /// Drop an index.
    DropIndex(DropIndexChange),
    /// Add a foreign key constraint.
    AddForeignKey(AddForeignKeyChange),
    /// Drop a foreign key constraint.
    DropForeignKey(DropForeignKeyChange),
    /// Add a check constraint.
    AddCheckConstraint(AddCheckConstraintChange),
    /// Drop a check constraint.
    DropCheckConstraint(DropCheckConstraintChange),
    /// YCQL: Create materialized view.
    CreateMaterializedView(CreateMaterializedViewChange),
    /// YCQL: Drop materialized view.
    DropMaterializedView(DropMaterializedViewChange),
    /// YCQL: Change partition/clustering key (requires new table).
    ChangeKeyStructure(ChangeKeyStructureChange),
    /// SQL: change a table's primary key or its split (requires new table).
    ChangeKey(ChangeKeyChange),
    /// SQL: a role reads a table's rows otherwise than its model says.
    ChangeReader(ChangeReaderChange),
    /// SQL: a role the model lets write a table does not.
    ChangeWriter(ChangeWriterChange),
    /// SQL: a table is placed otherwise than its model says (requires table recreation).
    ChangePlacement(ChangePlacementChange),
}

impl SchemaChange {
    /// Returns the safety tier for this change.
    pub fn safety_tier(&self) -> SafetyTier {
        match self {
            Self::CreateTable(_) => SafetyTier::Safe,
            Self::CreateIndex(c) if !c.unique => SafetyTier::Safe,
            Self::CreateMaterializedView(_) => SafetyTier::Safe,
            Self::AddColumn(c) if c.column.nullable || c.column.default.is_some() => {
                SafetyTier::Safe
            }

            Self::AddColumn(_) => SafetyTier::Review, // Non-null without default
            Self::CreateIndex(_) => SafetyTier::Review, // Unique index might fail
            Self::AddForeignKey(_) => SafetyTier::Review, // Might fail if data violates
            Self::AddCheckConstraint(_) => SafetyTier::Review, // Might fail if data violates
            Self::DropIndex(_) => SafetyTier::Review,
            Self::DropForeignKey(_) => SafetyTier::Review,
            Self::DropCheckConstraint(_) => SafetyTier::Review,

            Self::DropTable(_) => SafetyTier::Destructive,
            Self::DropColumn(_) => SafetyTier::Destructive,
            Self::RenameTable(_) => SafetyTier::Destructive,
            Self::RenameColumn(_) => SafetyTier::Destructive,
            Self::ReorderColumns(_) => SafetyTier::Review,
            Self::AlterColumn(_) => SafetyTier::Destructive,
            Self::DropMaterializedView(_) => SafetyTier::Destructive,
            Self::ChangeKeyStructure(_) => SafetyTier::Destructive,
            Self::ChangeKey(_) => SafetyTier::Destructive,
            Self::ChangeReader(_) | Self::ChangeWriter(_) => SafetyTier::Review,
            Self::ChangePlacement(_) => SafetyTier::Destructive,
        }
    }

    /// Returns a human-readable description.
    pub fn description(&self) -> String {
        match self {
            Self::CreateTable(c) => format!("Create table '{}'", c.table_name),
            Self::DropTable(c) => format!("Drop table '{}'", c.table_name),
            Self::RenameTable(c) => format!("Rename table '{}' to '{}'", c.old_name, c.new_name),
            Self::AddColumn(c) => format!("Add column '{}' to '{}'", c.column.name, c.table_name),
            Self::DropColumn(c) => {
                format!("Drop column '{}' from '{}'", c.column_name, c.table_name)
            }
            Self::AlterColumn(c) => {
                format!("Alter column '{}' in '{}'", c.column_name, c.table_name)
            }
            Self::RenameColumn(c) => format!(
                "Rename column '{}' to '{}' in '{}'",
                c.old_name, c.new_name, c.table_name
            ),
            Self::ReorderColumns(c) => format!("Reorder columns in '{}'", c.table_name),
            Self::CreateIndex(c) => {
                format!("Create index '{}' on '{}'", c.index_name, c.table_name)
            }
            Self::DropIndex(c) => format!("Drop index '{}' from '{}'", c.index_name, c.table_name),
            Self::AddForeignKey(c) => format!(
                "Add foreign key '{}' to '{}'",
                c.constraint_name, c.table_name
            ),
            Self::DropForeignKey(c) => format!(
                "Drop foreign key '{}' from '{}'",
                c.constraint_name, c.table_name
            ),
            Self::AddCheckConstraint(c) => added_check(c),
            Self::DropCheckConstraint(c) => dropped_check(c),
            Self::CreateMaterializedView(c) => {
                format!("Create materialized view '{}'", c.view_name)
            }
            Self::DropMaterializedView(c) => format!("Drop materialized view '{}'", c.view_name),
            Self::ChangeKeyStructure(c) => format!(
                "Change key structure for '{}' (requires table recreation)",
                c.table_name
            ),
            Self::ChangeKey(c) => format!(
                "Change the key of '{}' from ({}) to ({}) (requires table recreation)",
                c.table_name,
                crate::migration::render::key(&c.old_key),
                crate::migration::render::key(&c.new_key)
            ),
            Self::ChangeReader(c) => c.description(),
            Self::ChangeWriter(c) => c.description(),
            Self::ChangePlacement(c) => c.description(),
        }
    }
}

/// A check the database lacks: a model's own, or what the framework's says of its column.
fn added_check(change: &AddCheckConstraintChange) -> String {
    let table = &change.table_name;
    match StoredAs::of_check(&change.constraint_name) {
        Some((StoredAs::Sealed, column)) => unmarked(table, SealedColumn::new(column)),
        Some((stored, column)) => unrecorded(table, column, stored),
        None => format!(
            "Add check constraint '{}' to '{table}'",
            change.constraint_name
        ),
    }
}

/// A check the models do not declare: a model's own, or what the framework's says of its
/// column.
fn dropped_check(change: &DropCheckConstraintChange) -> String {
    match StoredAs::of_check(&change.constraint_name) {
        Some((StoredAs::Sealed, column)) => {
            marked_plain(&change.table_name, SealedColumn::new(column))
        }
        Some((_, column)) => left_in_transition(change, column),
        None => format!(
            "Drop check constraint '{}' ({}) from '{}'",
            change.constraint_name, change.expression, change.table_name
        ),
    }
}

/// How the models say a column is in the transition `stored`.
const fn attribute(stored: StoredAs) -> &'static str {
    match stored {
        StoredAs::Unsealing => "unsealing",
        _ => "sealing",
    }
}

/// A column the models convert in place while the database does not record it, as the
/// statement that does.
fn unrecorded(table: &str, column: &str, stored: StoredAs) -> String {
    let check = stored.check(column).map_or_else(String::new, |check| {
        format!("CONSTRAINT {} CHECK ({})", check.name, check.expression)
    });
    format!(
        "Column '{column}' of '{table}' is `{}` in its model and the database does not record \
         it; record it with `ALTER TABLE {table} ADD {check};`, which every value passes",
        attribute(stored)
    )
}

/// A column the database records as in transition while its model does not say so, as the
/// statement that takes the record.
fn left_in_transition(change: &DropCheckConstraintChange, column: &str) -> String {
    format!(
        "Column '{column}' of '{}' is recorded as converted in place and its model does not \
         say so; its values may be plain or envelopes. Take the record with `ALTER TABLE {} \
         DROP CONSTRAINT IF EXISTS {};` once they are what the model reads",
        change.table_name, change.table_name, change.constraint_name
    )
}

/// An encrypted column the database holds without its marker, as the statement that gives it.
fn unmarked(table: &str, marker: SealedColumn<'_>) -> String {
    format!(
        "Encrypted column '{}' of '{table}' lacks its marker; give it with `ALTER TABLE {table} \
         ADD {};`, which the database refuses while a stored value is no envelope",
        marker.column(),
        marker.constraint()
    )
}

/// A plain column the database holds with the marker of an encrypted one, as the statement
/// that takes it.
fn marked_plain(table: &str, marker: SealedColumn<'_>) -> String {
    format!(
        "Column '{}' of '{table}' is not encrypted and carries the marker of an encrypted \
         column; take it with `ALTER TABLE {table} DROP CONSTRAINT IF EXISTS {};`",
        marker.column(),
        marker.check_name()
    )
}

#[cfg(test)]
mod tests {
    use super::{AddCheckConstraintChange, DropCheckConstraintChange, SchemaChange};
    use crate::migration::{SafetyTier, TableCheckConstraint};

    #[test]
    fn a_marker_the_database_lacks_or_holds_too_many_is_the_statement_that_settles_it() {
        let marker = TableCheckConstraint::sealed("token");
        let lacking = SchemaChange::AddCheckConstraint(AddCheckConstraintChange {
            table_name: "accounts".to_owned(),
            constraint_name: marker.name.clone(),
            expression: marker.expression.clone(),
        });
        assert_eq!(lacking.safety_tier(), SafetyTier::Review);
        assert_eq!(
            lacking.description(),
            "Encrypted column 'token' of 'accounts' lacks its marker; give it with `ALTER TABLE \
             accounts ADD CONSTRAINT fundamental_sealed_token CHECK (token ~ \
             '^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"');`, which the database \
             refuses while a stored value is no envelope"
        );
        let left_over = SchemaChange::DropCheckConstraint(DropCheckConstraintChange {
            table_name: "accounts".to_owned(),
            constraint_name: marker.name,
            expression: marker.expression,
        });
        assert_eq!(left_over.safety_tier(), SafetyTier::Review);
        assert_eq!(
            left_over.description(),
            "Column 'token' of 'accounts' is not encrypted and carries the marker of an \
             encrypted column; take it with `ALTER TABLE accounts DROP CONSTRAINT IF EXISTS \
             fundamental_sealed_token;`"
        );
    }

    #[test]
    fn a_transition_the_database_and_the_models_disagree_on_is_described_as_one() {
        let check = crate::migration::StoredAs::Sealing
            .check("token")
            .expect("a check");
        let unrecorded = SchemaChange::AddCheckConstraint(AddCheckConstraintChange {
            table_name: "accounts".to_owned(),
            constraint_name: check.name.clone(),
            expression: check.expression.clone(),
        });
        assert_eq!(unrecorded.safety_tier(), SafetyTier::Review);
        assert_eq!(
            unrecorded.description(),
            "Column 'token' of 'accounts' is `sealing` in its model and the database does not \
             record it; record it with `ALTER TABLE accounts ADD CONSTRAINT \
             fundamental_sealing_token CHECK (token ~ '^|fundamental-sealing');`, which every \
             value passes"
        );
        let left = SchemaChange::DropCheckConstraint(DropCheckConstraintChange {
            table_name: "accounts".to_owned(),
            constraint_name: check.name,
            expression: check.expression,
        });
        assert!(
            left.description()
                .starts_with("Column 'token' of 'accounts' is recorded as converted in place"),
            "{}",
            left.description()
        );
    }

    #[test]
    fn a_declared_check_is_described_as_before() {
        let added = SchemaChange::AddCheckConstraint(AddCheckConstraintChange {
            table_name: "accounts".to_owned(),
            constraint_name: "accounts_kind".to_owned(),
            expression: "kind <> ''".to_owned(),
        });
        assert_eq!(
            added.description(),
            "Add check constraint 'accounts_kind' to 'accounts'"
        );
    }
}
