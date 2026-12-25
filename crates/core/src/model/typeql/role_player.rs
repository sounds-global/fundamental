//! [`RolePlayer`]: which entity plays one role of a relation, and how one player is found.

use super::label_eq::label_eq;

/// The entity type that plays one role of a relation model, and the attribute its instances are
/// found by.
///
/// A relation model holds its players' ids, so a relation is written by matching each player
/// as the `entity` whose `key` attribute has that id, and read back as those attributes' values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RolePlayer {
    /// The role's name within its relation.
    pub role: &'static str,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYERS: &[RolePlayer] = &[
        RolePlayer {
            role: "employee",
            entity: "person",
            key: "person-id",
        },
        RolePlayer {
            role: "employer",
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

    #[test]
    fn a_role_that_is_not_listed_is_played_by_nobody() {
        assert!(!RolePlayer::is_played_by(PLAYERS, "witness", "person"));
        assert!(!RolePlayer::is_played_by(&[], "employee", "person"));
    }
}
