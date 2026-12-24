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
    /// How many players one relation may have in this role.
    pub cardinality: Cardinality,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "relates {} {}", self.name, self.cardinality)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_states_how_many_may_play_it() {
        let role = Role {
            name: "employee",
            cardinality: Cardinality::ONE,
        };
        assert_eq!(role.to_string(), "relates employee @card(1..1)");
    }
}
