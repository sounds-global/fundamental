use fundamental_core::model::sql::SealedColumn;

/// Check constraint definition for schema.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCheckConstraint {
    /// Constraint name.
    pub name: String,
    /// Check expression.
    pub expression: String,
}

impl TableCheckConstraint {
    /// The marker of the encrypted column `column`: the check only the envelope of a
    /// ciphertext passes, under the name the framework owns ([`SealedColumn`]).
    #[must_use]
    pub fn sealed(column: &str) -> Self {
        let marker = SealedColumn::new(column);
        Self {
            name: marker.check_name(),
            expression: marker.check_expression(),
        }
    }

    /// The encrypted column this check marks, or `None` for a check a model declares.
    #[must_use]
    pub fn sealed_column(&self) -> Option<&str> {
        SealedColumn::of_check(&self.name).map(|marker| marker.column())
    }
}

#[cfg(test)]
mod tests {
    use super::TableCheckConstraint;

    #[test]
    fn a_marker_names_the_column_it_seals_and_a_declared_check_names_none() {
        let marker = TableCheckConstraint::sealed("token");
        assert_eq!(marker.name, "fundamental_sealed_token");
        assert_eq!(marker.sealed_column(), Some("token"));
        let declared = TableCheckConstraint {
            name: "accounts_kind".to_owned(),
            expression: "kind IN ('a', 'b')".to_owned(),
        };
        assert_eq!(declared.sealed_column(), None);
    }
}
