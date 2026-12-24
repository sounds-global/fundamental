//! [`EntityType`]: an entity type as TypeQL declares it.

use core::fmt;

use super::{Owns, Plays};

/// A TypeDB entity type.
///
/// Its [`Display`](fmt::Display) is the `define` statement that declares it. The attribute and
/// relation types it names are declared by their own statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityType {
    /// The type's label.
    pub label: &'static str,
    /// The label of the type it is a subtype of, if any. It inherits that type's ownerships
    /// and roles, so they are not repeated here.
    pub sub: Option<&'static str>,
    /// Whether it has no instances of its own (`@abstract`), only its subtypes'.
    pub is_abstract: bool,
    /// The attribute types it owns itself.
    pub owns: &'static [Owns],
    /// The roles it plays itself.
    pub plays: &'static [Plays],
}

impl fmt::Display for EntityType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entity {}", self.label)?;
        if self.is_abstract {
            f.write_str(" @abstract")?;
        }
        if let Some(parent) = self.sub {
            write!(f, ", sub {parent}")?;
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

    const ID: Owns = Owns {
        attribute: "person-id",
        cardinality: Cardinality::ONE,
        key: true,
        unique: true,
        constraints: &[],
    };

    #[test]
    fn an_entity_lists_what_it_owns_then_what_it_plays() {
        let person = EntityType {
            label: "person",
            sub: None,
            is_abstract: false,
            owns: &[ID],
            plays: &[Plays {
                relation: "employment",
                role: "employee",
            }],
        };
        assert_eq!(
            person.to_string(),
            "entity person, owns person-id @key, plays employment:employee;"
        );
    }

    #[test]
    fn an_abstract_subtype_says_both() {
        let page = EntityType {
            label: "page",
            sub: Some("content"),
            is_abstract: true,
            owns: &[],
            plays: &[],
        };
        assert_eq!(page.to_string(), "entity page @abstract, sub content;");
    }
}
