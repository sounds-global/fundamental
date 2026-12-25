//! [`Concept`]: what one variable of an answer row holds.

use fundamental_core::model::typeql::Value;

/// What a query answered for one variable.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Concept {
    /// An entity, by the label of its type.
    Entity {
        /// The label of the entity's type.
        label: String,
    },
    /// A relation, by the label of its type.
    Relation {
        /// The label of the relation's type.
        label: String,
    },
    /// An attribute: its type's label and the value it holds.
    Attribute {
        /// The label of the attribute's type.
        label: String,
        /// The value the attribute holds.
        value: Value,
    },
    /// A value that belongs to no attribute, such as a count.
    Value(Value),
    /// A type, by its label.
    Type {
        /// The type's label.
        label: String,
    },
    /// Nothing: an optional variable the answer left unbound.
    None,
}

impl Concept {
    /// The value this concept carries: an attribute's, or the value itself.
    #[must_use]
    pub const fn value(&self) -> Option<&Value> {
        match self {
            Self::Attribute { value, .. } | Self::Value(value) => Some(value),
            Self::Entity { .. } | Self::Relation { .. } | Self::Type { .. } | Self::None => None,
        }
    }

    /// The label of this concept's type, or of the type it is. A plain value and an unbound
    /// variable have none.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Entity { label }
            | Self::Relation { label }
            | Self::Attribute { label, .. }
            | Self::Type { label } => Some(label),
            Self::Value(_) | Self::None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_carries_its_label_and_its_value() {
        let name = Concept::Attribute {
            label: "person-name".to_owned(),
            value: Value::String("Ada".to_owned()),
        };
        assert_eq!(name.label(), Some("person-name"));
        assert_eq!(name.value(), Some(&Value::String("Ada".to_owned())));
    }

    #[test]
    fn a_plain_value_has_no_label_and_an_entity_no_value() {
        assert_eq!(Concept::Value(Value::Integer(3)).label(), None);
        let person = Concept::Entity {
            label: "person".to_owned(),
        };
        assert_eq!(person.value(), None);
        assert_eq!(Concept::None.value(), None);
    }
}
