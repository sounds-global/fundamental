//! [`EntityType`]: an entity type as TypeQL declares it.

use core::fmt;

use super::label_eq::label_eq;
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

impl EntityType {
    /// The label of the attribute type that identifies an instance: the one it owns as its
    /// `@key`, if it owns one itself.
    #[must_use]
    pub const fn key(&self) -> Option<&'static str> {
        let mut at = 0;
        while at < self.owns.len() {
            if self.owns[at].key {
                return Some(self.owns[at].attribute);
            }
            at += 1;
        }
        None
    }

    /// Whether it declares itself that it plays the role named `role` of the relation type
    /// labelled `relation`.
    #[must_use]
    pub const fn plays_role(&self, relation: &str, role: &str) -> bool {
        let mut at = 0;
        while at < self.plays.len() {
            if label_eq(self.plays[at].relation, relation) && label_eq(self.plays[at].role, role) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// The label of the attribute type that identifies an instance: its own `@key`, or the one
    /// it inherits from the nearest of `ancestors`, its supertypes.
    #[must_use]
    pub const fn key_in(&self, ancestors: &[Self]) -> Option<&'static str> {
        if let Some(key) = self.key() {
            return Some(key);
        }
        let mut at = 0;
        while at < ancestors.len() {
            if let Some(key) = ancestors[at].key() {
                return Some(key);
            }
            at += 1;
        }
        None
    }

    /// Whether it plays the role named `role` of the relation type labelled `relation`: it
    /// declares so itself, or inherits it from one of `ancestors`, its supertypes.
    #[must_use]
    pub const fn plays_role_in(&self, ancestors: &[Self], relation: &str, role: &str) -> bool {
        if self.plays_role(relation, role) {
            return true;
        }
        let mut at = 0;
        while at < ancestors.len() {
            if ancestors[at].plays_role(relation, role) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// Whether it owns itself the attribute type labelled `attribute`.
    #[must_use]
    pub const fn owns_attribute(&self, attribute: &str) -> bool {
        let mut at = 0;
        while at < self.owns.len() {
            if label_eq(self.owns[at].attribute, attribute) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// The first of `types` that owns itself the attribute type labelled `attribute`, by its
    /// label. A subtype inherits that ownership and cannot declare it again.
    #[must_use]
    pub const fn owner_among(types: &[Self], attribute: &str) -> Option<&'static str> {
        let mut at = 0;
        while at < types.len() {
            if types[at].owns_attribute(attribute) {
                return Some(types[at].label);
            }
            at += 1;
        }
        None
    }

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

    const PERSON: EntityType = EntityType {
        label: "person",
        sub: None,
        is_abstract: false,
        owns: &[
            Owns {
                attribute: "person-name",
                key: false,
                unique: false,
                ..ID
            },
            ID,
        ],
        plays: &[Plays {
            relation: "employment",
            role: "employee",
        }],
    };

    #[test]
    fn the_key_is_the_attribute_owned_as_one() {
        assert_eq!(PERSON.key(), Some("person-id"));
    }

    #[test]
    fn an_entity_that_owns_no_key_has_none() {
        let keyless = EntityType {
            owns: &[],
            ..PERSON
        };
        assert_eq!(keyless.key(), None);
    }

    #[test]
    fn an_entity_plays_the_roles_it_declares_and_no_other() {
        assert!(PERSON.plays_role("employment", "employee"));
        assert!(!PERSON.plays_role("employment", "employer"));
        assert!(!PERSON.plays_role("marriage", "employee"));
    }

    const CONTENT: EntityType = EntityType {
        label: "content",
        sub: None,
        is_abstract: true,
        owns: &[Owns {
            attribute: "content-id",
            ..ID
        }],
        plays: &[Plays {
            relation: "viewing",
            role: "viewed",
        }],
    };

    const POST: EntityType = EntityType {
        label: "post",
        sub: Some("content"),
        is_abstract: false,
        owns: &[],
        plays: &[],
    };

    #[test]
    fn a_subtype_is_keyed_by_the_nearest_key_above_it() {
        assert_eq!(POST.key(), None);
        assert_eq!(POST.key_in(&[CONTENT]), Some("content-id"));
        assert_eq!(PERSON.key_in(&[CONTENT]), Some("person-id"));
        assert_eq!(POST.key_in(&[]), None);
    }

    #[test]
    fn a_subtype_plays_what_its_supertypes_play() {
        assert!(!POST.plays_role("viewing", "viewed"));
        assert!(POST.plays_role_in(&[CONTENT], "viewing", "viewed"));
        assert!(PERSON.plays_role_in(&[], "employment", "employee"));
        assert!(!POST.plays_role_in(&[CONTENT], "viewing", "viewer"));
    }

    #[test]
    fn an_ownership_is_found_on_the_type_that_declares_it() {
        assert!(CONTENT.owns_attribute("content-id"));
        assert!(!POST.owns_attribute("content-id"));
        assert_eq!(
            EntityType::owner_among(&[POST, CONTENT], "content-id"),
            Some("content")
        );
        assert_eq!(EntityType::owner_among(&[POST, CONTENT], "person-id"), None);
    }

    #[test]
    fn a_type_descends_from_itself_and_from_its_supertypes_only() {
        assert!(POST.is_or_descends_from(&[CONTENT], "post"));
        assert!(POST.is_or_descends_from(&[CONTENT], "content"));
        assert!(!POST.is_or_descends_from(&[CONTENT], "person"));
        assert!(!CONTENT.is_or_descends_from(&[], "post"));
    }

    #[test]
    fn a_lineage_is_the_parent_then_its_own_ancestors() {
        const PINNED: [EntityType; 2] = EntityType::lineage(POST, &[CONTENT]);
        assert_eq!(PINNED, [POST, CONTENT]);
        let root: [EntityType; 1] = EntityType::lineage(CONTENT, &[]);
        assert_eq!(root, [CONTENT]);
    }

    #[test]
    #[should_panic(expected = "a lineage is the parent and each of its ancestors")]
    fn a_lineage_of_another_length_is_refused() {
        let _: [EntityType; 3] = EntityType::lineage(POST, &[CONTENT]);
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
