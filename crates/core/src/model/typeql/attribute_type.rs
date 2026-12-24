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
    /// What its instances hold.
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
        if self.independent {
            f.write_str(" @independent")?;
        }
        write!(f, ", value {}", self.value)?;
        for constraint in self.constraints {
            write!(f, " {constraint}")?;
        }
        f.write_str(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_attribute_names_its_value_type() {
        let name = AttributeType {
            label: "person-name",
            value: ValueType::String,
            constraints: &[],
            independent: false,
        };
        assert_eq!(name.to_string(), "attribute person-name, value string;");
    }

    #[test]
    fn constraints_follow_the_value_type() {
        let email = AttributeType {
            label: "email",
            value: ValueType::String,
            constraints: &[ValueConstraint::Regex("^.+@.+$")],
            independent: true,
        };
        assert_eq!(
            email.to_string(),
            r#"attribute email @independent, value string @regex("^.+@.+$");"#
        );
    }
}
