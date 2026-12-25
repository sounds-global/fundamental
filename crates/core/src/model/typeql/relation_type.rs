//! [`RelationType`]: a relation type as TypeQL declares it.

use core::fmt;

use super::label_eq::label_eq;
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

impl RelationType {
    /// Whether it is the type labelled `label`, or a subtype of it: one of `ancestors`, its
    /// supertypes, has that label.
    #[must_use]
    pub const fn is_or_descends_from(&self, ancestors: &[Self], label: &str) -> bool {
        if label_eq(self.label, label) {
            return true;
        }
        let mut at = 0;
        while at < ancestors.len() {
            if label_eq(ancestors[at].label, label) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// The role named `name` that it relates itself.
    #[must_use]
    pub const fn role(&self, name: &str) -> Option<Role> {
        let mut at = 0;
        while at < self.relates.len() {
            if label_eq(self.relates[at].name, name) {
                return Some(self.relates[at]);
            }
            at += 1;
        }
        None
    }

    /// The supertypes of a type whose direct supertype is `parent`, nearest first: `parent`,
    /// then `ancestors`, which are `parent`'s own.
    ///
    /// # Panics
    /// When `N` is not one more than the length of `ancestors`. A derive writes both, so this
    /// is a compile error and never a running program's.
    #[must_use]
    pub const fn lineage<const N: usize>(parent: Self, ancestors: &[Self]) -> [Self; N] {
        assert!(
            N == ancestors.len() + 1,
            "a lineage is the parent and each of its ancestors"
        );
        let mut lineage = [parent; N];
        let mut at = 0;
        while at < ancestors.len() {
            lineage[at + 1] = ancestors[at];
            at += 1;
        }
        lineage
    }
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

    const SUBJECT: Role = Role {
        name: "subject",
        specialises: None,
        is_abstract: true,
        cardinality: Cardinality::ONE,
    };

    const INTERACTION: RelationType = RelationType {
        label: "interaction",
        sub: None,
        is_abstract: true,
        relates: &[SUBJECT],
        owns: &[],
        plays: &[],
    };

    const VIEWING: RelationType = RelationType {
        label: "viewing",
        sub: Some("interaction"),
        is_abstract: false,
        relates: &[Role {
            name: "viewer",
            specialises: Some("subject"),
            is_abstract: false,
            cardinality: Cardinality::ONE,
        }],
        owns: &[],
        plays: &[],
    };

    #[test]
    fn a_subtype_names_its_supertype_and_the_role_it_specialises() {
        assert_eq!(
            INTERACTION.to_string(),
            "relation interaction @abstract, relates subject @abstract @card(1..1);"
        );
        assert_eq!(
            VIEWING.to_string(),
            "relation viewing, sub interaction, relates viewer as subject @card(1..1);"
        );
    }

    #[test]
    fn a_relation_descends_from_itself_and_from_its_supertypes_only() {
        assert!(VIEWING.is_or_descends_from(&[INTERACTION], "viewing"));
        assert!(VIEWING.is_or_descends_from(&[INTERACTION], "interaction"));
        assert!(!INTERACTION.is_or_descends_from(&[], "viewing"));
    }

    #[test]
    fn a_role_is_found_by_its_name_on_the_type_that_relates_it() {
        assert_eq!(INTERACTION.role("subject"), Some(SUBJECT));
        assert_eq!(VIEWING.role("subject"), None);
    }

    #[test]
    fn a_lineage_is_the_parent_then_its_own_ancestors() {
        const LINEAGE: [RelationType; 2] = RelationType::lineage(VIEWING, &[INTERACTION]);
        assert_eq!(LINEAGE, [VIEWING, INTERACTION]);
    }

    #[test]
    #[should_panic(expected = "a lineage is the parent and each of its ancestors")]
    fn a_lineage_of_another_length_is_refused() {
        let _: [RelationType; 1] = RelationType::lineage(VIEWING, &[INTERACTION]);
    }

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
