//! [`RolePlayer`]: which entity plays one role of a relation, and how one player is found.

use super::label_eq::label_eq;
use super::{EntityType, Role};

/// The entity type that plays one role of a relation model, and the attribute its instances are
/// found by.
///
/// A relation model holds its players' ids, so a relation is written by matching each player
/// as the `entity` whose `key` attribute has that id, and read back as those attributes' values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RolePlayer {
    /// The role's name within its relation.
    pub role: &'static str,
    /// The label of the relation type that declares the role: the model's own, or for a role
    /// it inherits the supertype's. TypeDB labels the role type `<relation>:<role>`.
    pub relation: &'static str,
    /// Whether the role is abstract: it takes no player itself, only through a role of a
    /// subtype that specialises it, so no stored player is ever read under it.
    pub is_abstract: bool,
    /// The label of the entity type that plays the role.
    pub entity: &'static str,
    /// The label of that entity type's `@key` attribute type, which holds a player's id.
    pub key: &'static str,
}

impl RolePlayer {
    /// Whether `players` says the entity type labelled `entity` plays the role named `role`.
    #[must_use]
    pub const fn is_played_by(players: &[Self], role: &str, entity: &str) -> bool {
        let mut at = 0;
        while at < players.len() {
            if label_eq(players[at].role, role) && label_eq(players[at].entity, entity) {
                return true;
            }
            at += 1;
        }
        false
    }

    /// The player of the role named `role`, if `players` lists it.
    #[must_use]
    pub const fn of_role(players: &[Self], role: &str) -> Option<Self> {
        let mut at = 0;
        while at < players.len() {
            if label_eq(players[at].role, role) {
                return Some(players[at]);
            }
            at += 1;
        }
        None
    }

    /// Whether the role named `role` is played by the entity type labelled `entity` or by one of
    /// its subtypes, which inherits the role from it.
    ///
    /// `ancestors` holds the supertypes of each of `players`' entity types, in the same order,
    /// as [`TypeqlRelation::PLAYER_ANCESTORS`](crate::model::TypeqlRelation::PLAYER_ANCESTORS)
    /// does; a player it has no entry for has no supertype.
    #[must_use]
    pub const fn is_played_under(
        players: &[Self],
        ancestors: &[&[EntityType]],
        role: &str,
        entity: &str,
    ) -> bool {
        let mut at = 0;
        while at < players.len() && !label_eq(players[at].role, role) {
            at += 1;
        }
        if at == players.len() {
            return false;
        }
        label_eq(players[at].entity, entity)
            || (at < ancestors.len() && labelled(ancestors[at], entity))
    }

    /// How many of `inherited`, the players of a supertype's roles, a subtype that relates
    /// `relates` itself still has: every one whose role none of `relates` specialises.
    #[must_use]
    pub const fn inherited_len(inherited: &[Self], relates: &[Role]) -> usize {
        let mut kept = 0;
        let mut at = 0;
        while at < inherited.len() {
            if !specialised(relates, inherited[at].role) {
                kept += 1;
            }
            at += 1;
        }
        kept
    }

    /// The players of every role of a subtype: `own`, those of the roles it relates itself,
    /// then each of `inherited`, its supertype's, whose role none of `relates` specialises.
    ///
    /// # Panics
    /// When `N` is not the length of `own` plus
    /// [`inherited_len`](Self::inherited_len). A derive writes both, so this is a compile error
    /// and never a running program's.
    #[must_use]
    pub const fn with_inherited<const N: usize>(
        own: &[Self],
        inherited: &[Self],
        relates: &[Role],
    ) -> [Self; N] {
        assert!(
            N == own.len() + Self::inherited_len(inherited, relates),
            "the players are the relation's own and each it inherits"
        );
        let mut players = [Self {
            role: "",
            relation: "",
            is_abstract: false,
            entity: "",
            key: "",
        }; N];
        let mut next = 0;
        while next < own.len() {
            players[next] = own[next];
            next += 1;
        }
        let mut at = 0;
        while at < inherited.len() {
            if !specialised(relates, inherited[at].role) {
                players[next] = inherited[at];
                next += 1;
            }
            at += 1;
        }
        players
    }
}

/// Whether one of `types` is labelled `label`.
const fn labelled(types: &[EntityType], label: &str) -> bool {
    let mut at = 0;
    while at < types.len() {
        if label_eq(types[at].label, label) {
            return true;
        }
        at += 1;
    }
    false
}

/// Whether one of `relates` specialises the role named `role`.
const fn specialised(relates: &[Role], role: &str) -> bool {
    let mut at = 0;
    while at < relates.len() {
        if let Some(parent) = relates[at].specialises
            && label_eq(parent, role)
        {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYERS: &[RolePlayer] = &[
        RolePlayer {
            role: "employee",
            relation: "employment",
            is_abstract: false,
            entity: "person",
            key: "person-id",
        },
        RolePlayer {
            role: "employer",
            relation: "employment",
            is_abstract: false,
            entity: "company",
            key: "company-id",
        },
    ];

    #[test]
    fn a_role_is_played_by_the_entity_it_names() {
        assert!(RolePlayer::is_played_by(PLAYERS, "employee", "person"));
        assert!(RolePlayer::is_played_by(PLAYERS, "employer", "company"));
    }

    #[test]
    fn a_role_is_not_played_by_another_roles_entity() {
        assert!(!RolePlayer::is_played_by(PLAYERS, "employer", "person"));
    }

    const CONTENT: EntityType = EntityType {
        label: "content",
        sub: None,
        is_abstract: true,
        owns: &[],
        plays: &[],
    };

    const VIEWED: &[RolePlayer] = &[RolePlayer {
        role: "viewed",
        relation: "viewing",
        is_abstract: false,
        entity: "post",
        key: "content-id",
    }];

    #[test]
    fn a_role_is_played_under_the_supertype_of_the_entity_it_names() {
        let above: &[&[EntityType]] = &[&[CONTENT]];
        assert!(RolePlayer::is_played_under(VIEWED, above, "viewed", "post"));
        assert!(RolePlayer::is_played_under(
            VIEWED, above, "viewed", "content"
        ));
        assert!(!RolePlayer::is_played_under(
            VIEWED, above, "viewed", "person"
        ));
        assert!(!RolePlayer::is_played_under(
            VIEWED, above, "viewer", "post"
        ));
    }

    #[test]
    fn a_player_with_no_listed_supertypes_is_played_by_itself_alone() {
        assert!(RolePlayer::is_played_under(VIEWED, &[], "viewed", "post"));
        assert!(!RolePlayer::is_played_under(
            VIEWED,
            &[],
            "viewed",
            "content"
        ));
    }

    const VIEWER: Role = Role {
        name: "viewer",
        specialises: Some("employee"),
        is_abstract: false,
        cardinality: crate::model::typeql::Cardinality::ONE,
    };

    #[test]
    fn a_subtype_keeps_the_players_of_the_roles_it_does_not_specialise() {
        assert_eq!(RolePlayer::inherited_len(PLAYERS, &[VIEWER]), 1);
        assert_eq!(RolePlayer::inherited_len(PLAYERS, &[]), 2);
        const ALL: [RolePlayer; 2] = RolePlayer::with_inherited(VIEWED, PLAYERS, &[VIEWER]);
        assert_eq!(ALL, [VIEWED[0], PLAYERS[1]]);
    }

    #[test]
    #[should_panic(expected = "the players are the relation's own and each it inherits")]
    fn a_list_of_players_of_another_length_is_refused() {
        let _: [RolePlayer; 3] = RolePlayer::with_inherited(VIEWED, PLAYERS, &[VIEWER]);
    }

    #[test]
    fn the_player_of_a_role_is_found_by_the_roles_name() {
        assert_eq!(RolePlayer::of_role(PLAYERS, "employer"), Some(PLAYERS[1]));
        assert_eq!(RolePlayer::of_role(PLAYERS, "witness"), None);
    }

    #[test]
    fn a_role_that_is_not_listed_is_played_by_nobody() {
        assert!(!RolePlayer::is_played_by(PLAYERS, "witness", "person"));
        assert!(!RolePlayer::is_played_by(&[], "employee", "person"));
    }
}
