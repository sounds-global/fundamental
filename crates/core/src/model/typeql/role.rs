//! [`Role`]: one role a relation type relates.

use core::fmt;

use super::Cardinality;

/// A role of a relation type, and how many players one relation may have in it.
///
/// Its [`Display`](fmt::Display) is the `relates` clause of the relation's `define` statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Role {
    /// The role's name, scoped by its relation: `employment:employee` is named `employee`.
    pub name: &'static str,
    /// The role of the relation's supertype this one specialises (`relates father as parent`).
    /// The relation's instances then take players in this role and no longer in that one.
    pub specialises: Option<&'static str>,
    /// Whether the role is abstract: only a subtype's role that specialises it takes players.
    pub is_abstract: bool,
    /// How many players one relation may have in this role.
    pub cardinality: Cardinality,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "relates {}", self.name)?;
        if let Some(specialised) = self.specialises {
            write!(f, " as {specialised}")?;
        }
        if self.is_abstract {
            f.write_str(" @abstract")?;
        }
        write!(f, " {}", self.cardinality)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPLOYEE: Role = Role {
        name: "employee",
        specialises: None,
        is_abstract: false,
        cardinality: Cardinality::ONE,
    };

    #[test]
    fn a_role_states_how_many_may_play_it() {
        assert_eq!(EMPLOYEE.to_string(), "relates employee @card(1..1)");
    }

    #[test]
    fn a_role_names_the_one_it_specialises() {
        let father = Role {
            name: "father",
            specialises: Some("parent"),
            ..EMPLOYEE
        };
        assert_eq!(father.to_string(), "relates father as parent @card(1..1)");
    }

    #[test]
    fn an_abstract_role_says_so() {
        let subject = Role {
            name: "subject",
            is_abstract: true,
            ..EMPLOYEE
        };
        assert_eq!(subject.to_string(), "relates subject @abstract @card(1..1)");
    }
}
