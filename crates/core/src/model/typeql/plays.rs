//! [`Plays`]: one role an entity or relation type may play.

use core::fmt;

use super::RelationType;
use super::label_eq::label_eq;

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

impl Plays {
    /// The role of `relation` that the field named `field` of its model declares, as what its
    /// player plays.
    ///
    /// `fields` names the model's role fields in the order of `relation`'s roles, as
    /// [`TypeqlRelation::ROLE_FIELDS`](crate::model::TypeqlRelation::ROLE_FIELDS) does. `None`
    /// when no role field has that name.
    #[must_use]
    pub const fn of_field(relation: &RelationType, fields: &[&str], field: &str) -> Option<Self> {
        let mut at = 0;
        while at < fields.len() && at < relation.relates.len() {
            if label_eq(fields[at], field) {
                return Some(Self {
                    relation: relation.label,
                    role: relation.relates[at].name,
                });
            }
            at += 1;
        }
        None
    }
}

impl fmt::Display for Plays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "plays {}:{}", self.relation, self.role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::typeql::{Cardinality, Role};

    #[test]
    fn a_role_is_scoped_by_its_relation() {
        let plays = Plays {
            relation: "employment",
            role: "employee",
        };
        assert_eq!(plays.to_string(), "plays employment:employee");
    }

    const EMPLOYMENT: RelationType = RelationType {
        label: "employment",
        sub: None,
        is_abstract: false,
        relates: &[
            Role {
                name: "employee",
                specialises: None,
                is_abstract: false,
                cardinality: Cardinality::ONE,
            },
            Role {
                name: "boss",
                specialises: None,
                is_abstract: false,
                cardinality: Cardinality::ONE,
            },
        ],
        owns: &[],
        plays: &[],
    };

    #[test]
    fn a_field_names_the_role_it_declares_whatever_the_role_is_called() {
        let fields = &["employee", "team_lead"];
        assert_eq!(
            Plays::of_field(&EMPLOYMENT, fields, "team_lead"),
            Some(Plays {
                relation: "employment",
                role: "boss",
            })
        );
    }

    #[test]
    fn a_field_that_declares_no_role_names_none() {
        let fields = &["employee", "team_lead"];
        assert_eq!(Plays::of_field(&EMPLOYMENT, fields, "boss"), None);
        assert_eq!(Plays::of_field(&EMPLOYMENT, &[], "employee"), None);
    }
}
