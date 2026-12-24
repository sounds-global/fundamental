//! [`AttributeType`]: an attribute type as TypeQL declares it.

use core::fmt;

use super::{ValueConstraint, ValueType};

/// A TypeDB attribute type.
///
/// Attribute types are global to a database: every owner of `label` shares the one type and
/// its constraints. Its [`Display`](fmt::Display) is the `define` statement that declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttributeType {
    /// The type's label.
    pub label: &'static str,
    /// The attribute type this one is a subtype of. An owner of the supertype's values is
    /// matched by this type's values too, and the value type is the supertype's.
    pub sub: Option<&'static str>,
    /// Whether the type is abstract: it has no instances of its own, only its subtypes do.
    pub is_abstract: bool,
    /// What its instances hold. A subtype holds what its supertype does and does not say it
    /// again, unless it adds `constraints`.
    pub value: ValueType,
    /// The limits on every value of the type, whoever owns it.
    pub constraints: &'static [ValueConstraint],
    /// Whether an instance outlives its last owner (`@independent`). Without it TypeDB hides
    /// an unowned attribute at once and removes it at commit.
    pub independent: bool,
}

impl fmt::Display for AttributeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "attribute {}", self.label)?;
        if self.is_abstract {
            f.write_str(" @abstract")?;
        }
        if self.independent {
            f.write_str(" @independent")?;
        }
        if let Some(parent) = self.sub {
            write!(f, ", sub {parent}")?;
        }
        if self.sub.is_none() || !self.constraints.is_empty() {
            write!(f, ", value {}", self.value)?;
        }
        for constraint in self.constraints {
            write!(f, " {constraint}")?;
        }
        f.write_str(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: AttributeType = AttributeType {
        label: "person-name",
        sub: None,
        is_abstract: false,
        value: ValueType::String,
        constraints: &[],
        independent: false,
    };

    #[test]
    fn a_plain_attribute_names_its_value_type() {
        assert_eq!(NAME.to_string(), "attribute person-name, value string;");
    }

    #[test]
    fn constraints_follow_the_value_type() {
        let email = AttributeType {
            label: "email",
            constraints: &[ValueConstraint::Regex("^.+@.+$")],
            independent: true,
            ..NAME
        };
        assert_eq!(
            email.to_string(),
            r#"attribute email @independent, value string @regex("^.+@.+$");"#
        );
    }

    #[test]
    fn an_abstract_attribute_says_so() {
        let id = AttributeType {
            label: "id",
            is_abstract: true,
            ..NAME
        };
        assert_eq!(id.to_string(), "attribute id @abstract, value string;");
    }

    #[test]
    fn a_subtype_names_its_supertype_and_not_the_value_again() {
        let page_id = AttributeType {
            label: "page-id",
            sub: Some("id"),
            ..NAME
        };
        assert_eq!(page_id.to_string(), "attribute page-id, sub id;");
    }
}
