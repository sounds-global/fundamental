//! [`RelationType`]: a relation type as TypeQL declares it.

use core::fmt;

use super::{Owns, Plays, Role};

/// A TypeDB relation type.
///
/// Its [`Display`](fmt::Display) is the `define` statement that declares it. A relation with
/// no player in any role is removed by TypeDB at commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RelationType {
    /// The type's label.
    pub label: &'static str,
    /// The label of the type it is a subtype of, if any.
    pub sub: Option<&'static str>,
    /// Whether it has no instances of its own (`@abstract`), only its subtypes'.
    pub is_abstract: bool,
    /// The roles it relates itself. A relation type must relate at least one.
    pub relates: &'static [Role],
    /// The attribute types it owns itself.
    pub owns: &'static [Owns],
    /// The roles it plays itself in other relations.
    pub plays: &'static [Plays],
}

impl fmt::Display for RelationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "relation {}", self.label)?;
        if self.is_abstract {
            f.write_str(" @abstract")?;
        }
        if let Some(parent) = self.sub {
            write!(f, ", sub {parent}")?;
        }
        for role in self.relates {
            write!(f, ", {role}")?;
        }
        for owns in self.owns {
            write!(f, ", {owns}")?;
        }
        for plays in self.plays {
            write!(f, ", {plays}")?;
        }
        f.write_str(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::typeql::Cardinality;

    #[test]
    fn a_relation_lists_its_roles_before_what_it_owns() {
        let employment = RelationType {
            label: "employment",
            sub: None,
            is_abstract: false,
            relates: &[
                Role {
                    specialises: None,
                    is_abstract: false,
                    name: "employee",
                    cardinality: Cardinality::ONE,
                },
                Role {
                    specialises: None,
                    is_abstract: false,
                    name: "employer",
                    cardinality: Cardinality::ONE,
                },
            ],
            owns: &[Owns {
                attribute: "employment-since",
                cardinality: Cardinality::ONE,
                key: false,
                unique: false,
                constraints: &[],
            }],
            plays: &[],
        };
        assert_eq!(
            employment.to_string(),
            "relation employment, relates employee @card(1..1), relates employer @card(1..1), \
             owns employment-since @card(1..1);"
        );
    }
}
