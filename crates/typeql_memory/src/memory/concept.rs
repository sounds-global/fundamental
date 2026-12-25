use fundamental_core::model::typeql::Value;

/// What one variable of an answer row is bound to.
///
/// An instance carries its type's label, as a server sends it with the gRPC default
/// `include_instance_types`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Concept {
    /// An entity.
    Entity {
        /// The label of its type.
        label: String,
    },
    /// A relation.
    Relation {
        /// The label of its type.
        label: String,
    },
    /// An attribute.
    Attribute {
        /// The label of its type.
        label: String,
        /// Its value.
        value: Value,
    },
    /// A value that is no attribute: a `let`, a `reduce` or a function's result.
    Value(Value),
    /// An entity type.
    EntityType {
        /// Its label.
        label: String,
    },
    /// A relation type.
    RelationType {
        /// Its label.
        label: String,
    },
    /// An attribute type.
    AttributeType {
        /// Its label.
        label: String,
    },
    /// A role type.
    RoleType {
        /// Its label with its relation's, e.g. `friendship:friend`.
        label: String,
    },
    /// A list of instances or values.
    List(Vec<Concept>),
    /// Nothing: an optional variable, as of a `try`, that matched nothing.
    None,
}

impl Concept {
    /// The label of the instance's type, or of the type itself; `None` for a value, a list
    /// and an unbound variable.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Entity { label }
            | Self::Relation { label }
            | Self::Attribute { label, .. }
            | Self::EntityType { label }
            | Self::RelationType { label }
            | Self::AttributeType { label }
            | Self::RoleType { label } => Some(label),
            Self::Value(_) | Self::List(_) | Self::None => None,
        }
    }

    /// The value of an attribute or of a plain value; `None` for anything else.
    #[must_use]
    pub const fn value(&self) -> Option<&Value> {
        match self {
            Self::Attribute { value, .. } | Self::Value(value) => Some(value),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_has_a_label_and_a_value() {
        let concept = Concept::Attribute {
            label: "name".into(),
            value: Value::Integer(3),
        };
        assert_eq!(concept.label(), Some("name"));
        assert_eq!(concept.value(), Some(&Value::Integer(3)));
    }

    #[test]
    fn an_unbound_variable_has_neither() {
        assert_eq!(Concept::None.label(), None);
        assert_eq!(Concept::None.value(), None);
    }

    #[test]
    fn an_entity_has_a_label_and_no_value() {
        let concept = Concept::Entity {
            label: "person".into(),
        };
        assert_eq!(concept.label(), Some("person"));
        assert_eq!(concept.value(), None);
    }
}
