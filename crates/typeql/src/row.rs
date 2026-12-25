//! [`Row`]: one answer of a query that returns rows.

use crate::Concept;

/// One answer row: what the query found for each variable it selected.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    columns: Vec<(String, Concept)>,
}

impl Row {
    /// A row of `columns`: each variable's name, without its `$`, and what it holds.
    #[must_use]
    pub const fn new(columns: Vec<(String, Concept)>) -> Self {
        Self { columns }
    }

    /// What the row holds for `variable`, or `None` when the query selected no such variable.
    #[must_use]
    pub fn get(&self, variable: &str) -> Option<&Concept> {
        self.columns
            .iter()
            .find(|(name, _)| name == variable)
            .map(|(_, concept)| concept)
    }

    /// Every column, in the order the query selected them.
    #[must_use]
    pub fn columns(&self) -> &[(String, Concept)] {
        &self.columns
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::Value;

    use super::*;

    #[test]
    fn a_row_answers_for_the_variables_it_selected() {
        let row = Row::new(vec![("c".to_owned(), Concept::Value(Value::Integer(2)))]);
        assert_eq!(row.get("c"), Some(&Concept::Value(Value::Integer(2))));
        assert_eq!(row.get("d"), None);
        assert_eq!(row.columns().len(), 1);
    }
}
