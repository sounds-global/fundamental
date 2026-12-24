//! [`Plays`]: one role an entity or relation type may play.

use core::fmt;

/// A role an instance of the type may take in a relation.
///
/// Its [`Display`](fmt::Display) is the `plays` clause of the player's `define` statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Plays {
    /// The label of the relation type.
    pub relation: &'static str,
    /// The role's name within that relation.
    pub role: &'static str,
}

impl fmt::Display for Plays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "plays {}:{}", self.relation, self.role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_is_scoped_by_its_relation() {
        let plays = Plays {
            relation: "employment",
            role: "employee",
        };
        assert_eq!(plays.to_string(), "plays employment:employee");
    }
}
