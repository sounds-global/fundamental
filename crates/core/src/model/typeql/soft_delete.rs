//! [`SoftDelete`]: what marks an instance of a model as deleted without removing it.

use alloc::vec::Vec;

/// How the instances of one model are soft-deleted, and what hides one from a default read.
///
/// A model declared with `soft_delete` owns one optional attribute, its *marker*, which holds
/// the moment an instance was deleted. An instance that owns it is deleted: it stays stored,
/// keeps its key, and a default read leaves it out. A subtype is marked by its supertype's
/// marker.
///
/// A relation is also hidden while one of its players is deleted, so it lists the marker of
/// each entity type that plays one of its roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoftDelete {
    /// The label of the marker attribute type the model's own type declares, or `None` when it
    /// declares none.
    pub own: Option<&'static str>,
    /// For a relation, the marker of the entity type that plays each of its own roles, in role
    /// order: `None` for a player that is not soft-deletable. Empty for an entity.
    pub players: &'static [Option<&'static str>],
    /// What the model's supertype says, for a subtype.
    pub inherited: Option<&'static Self>,
}

impl SoftDelete {
    /// A model that is not soft-deletable, and has no player that is.
    pub const NONE: Self = Self {
        own: None,
        players: &[],
        inherited: None,
    };

    /// The label of the attribute type that marks an instance as deleted: the model's own, or
    /// the nearest one it inherits. `None` for a model that is not soft-deletable.
    #[must_use]
    pub const fn marker(&self) -> Option<&'static str> {
        let mut at = self;
        loop {
            if let Some(marker) = at.own {
                return Some(marker);
            }
            match at.inherited {
                Some(above) => at = above,
                None => return None,
            }
        }
    }

    /// The marker of every soft-deletable entity type that plays a role of the relation, its
    /// own roles first and then those it inherits, each once.
    #[must_use]
    pub fn player_markers(&self) -> Vec<&'static str> {
        let mut markers = Vec::new();
        let mut at = Some(self);
        while let Some(declared) = at {
            for marker in declared.players.iter().flatten() {
                push_once(&mut markers, marker);
            }
            at = declared.inherited;
        }
        markers
    }

    /// Whether a default read hides any instance of the model: it has a
    /// [`marker`](Self::marker), or a soft-deletable entity type plays one of its roles.
    #[must_use]
    pub const fn hides(&self) -> bool {
        let mut at = self;
        loop {
            if at.own.is_some() || any_marked(at.players) {
                return true;
            }
            match at.inherited {
                Some(above) => at = above,
                None => return false,
            }
        }
    }
}

/// Whether one of `players` is soft-deletable.
const fn any_marked(players: &[Option<&'static str>]) -> bool {
    let mut at = 0;
    while at < players.len() {
        if players[at].is_some() {
            return true;
        }
        at += 1;
    }
    false
}

/// Adds `marker` to `markers` unless it is there: one entity type may play two roles.
fn push_once(markers: &mut Vec<&'static str>, marker: &'static str) {
    if !markers.contains(&marker) {
        markers.push(marker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTENT: SoftDelete = SoftDelete {
        own: Some("content-deleted-at"),
        players: &[],
        inherited: None,
    };

    const POST: SoftDelete = SoftDelete {
        own: None,
        players: &[],
        inherited: Some(&CONTENT),
    };

    #[test]
    fn a_model_that_declares_none_has_no_marker() {
        assert_eq!(SoftDelete::NONE.marker(), None);
        assert!(SoftDelete::NONE.player_markers().is_empty());
    }

    #[test]
    fn a_subtype_is_marked_by_its_supertypes_marker() {
        assert_eq!(CONTENT.marker(), Some("content-deleted-at"));
        assert_eq!(POST.marker(), Some("content-deleted-at"));
    }

    #[test]
    fn a_relation_lists_each_marker_of_its_players_once_its_own_roles_first() {
        const EMPLOYMENT: SoftDelete = SoftDelete {
            own: None,
            players: &[Some("person-deleted-at"), None, Some("person-deleted-at")],
            inherited: None,
        };
        const CONTRACT: SoftDelete = SoftDelete {
            own: Some("contract-deleted-at"),
            players: &[Some("company-deleted-at")],
            inherited: Some(&EMPLOYMENT),
        };
        assert_eq!(EMPLOYMENT.player_markers(), ["person-deleted-at"]);
        assert_eq!(
            CONTRACT.player_markers(),
            ["company-deleted-at", "person-deleted-at"]
        );
        assert_eq!(CONTRACT.marker(), Some("contract-deleted-at"));
    }

    #[test]
    fn a_default_read_hides_what_has_a_marker_or_a_soft_deletable_player() {
        const REVIEW: SoftDelete = SoftDelete {
            own: None,
            players: &[None, Some("person-deleted-at")],
            inherited: None,
        };
        const SEQUEL: SoftDelete = SoftDelete {
            own: None,
            players: &[None, None],
            inherited: None,
        };
        const REREVIEW: SoftDelete = SoftDelete {
            own: None,
            players: &[],
            inherited: Some(&REVIEW),
        };
        assert!(!SoftDelete::NONE.hides());
        assert!(!SEQUEL.hides());
        assert!(CONTENT.hides());
        assert!(POST.hides());
        assert!(REVIEW.hides());
        assert!(REREVIEW.hides());
    }
}
