use fundamental_core::model::typeql::Value;

use super::Concept;

/// One answer row: each variable of the query with what it is bound to, sorted by variable
/// name as a server sends them.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    columns: Vec<(String, Concept)>,
}

impl Row {
    /// A row of these columns, which the caller has sorted by name.
    pub(crate) const fn new(columns: Vec<(String, Concept)>) -> Self {
        Self { columns }
    }

    /// Every column, sorted by variable name; a name has no `$`.
    #[must_use]
    pub fn columns(&self) -> &[(String, Concept)] {
        &self.columns
    }

    /// What `variable` (without its `$`) is bound to; `None` when the row has no such column.
    #[must_use]
    pub fn get(&self, variable: &str) -> Option<&Concept> {
        self.columns
            .iter()
            .find(|(name, _)| name == variable)
            .map(|(_, concept)| concept)
    }

    /// The value `variable` holds, when it is bound to an attribute or a plain value.
    #[must_use]
    pub fn value(&self, variable: &str) -> Option<&Value> {
        self.get(variable).and_then(Concept::value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Row {
        Row::new(vec![
            ("age".into(), Concept::Value(Value::Integer(4))),
            (
                "who".into(),
                Concept::Entity {
                    label: "person".into(),
                },
            ),
        ])
    }

    #[test]
    fn a_column_is_found_by_its_variable_name() {
        assert_eq!(
            row().get("who"),
            Some(&Concept::Entity {
                label: "person".into()
            })
        );
        assert_eq!(row().value("age"), Some(&Value::Integer(4)));
    }

    #[test]
    fn a_missing_column_and_an_instance_have_no_value() {
        assert_eq!(row().get("nope"), None);
        assert_eq!(row().value("who"), None);
        assert_eq!(row().columns().len(), 2);
    }
}
