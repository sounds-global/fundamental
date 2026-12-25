//! [`Var`]: which instance of a query a handle stands for.

use alloc::vec::Vec;
use core::hash::{Hash, Hasher};

use super::Hop;
use crate::model::typeql::SoftDelete;

/// The instance a handle stands for: one the query selects, or one reached from it.
///
/// A query selects its root entity in slot `0` and each instance joined with it in the next
/// slot. Inside a filter, a traversal reaches further instances, each one [`Hop`] away from the
/// last. A `Var` carries no variable name: the query names its variables when it is lowered, so
/// the same filter always lowers to the same text.
///
/// Two are the same instance when they are the same hops from the same slot: how what a hop
/// reaches is soft-deleted is a fact about the model, and tells no two instances apart.
#[derive(Debug, Clone)]
pub struct Var {
    slot: usize,
    /// Each hop from the selected instance, with how what it reaches is soft-deleted.
    hops: Vec<(Hop, SoftDelete)>,
}

impl PartialEq for Var {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot && self.path().eq(other.path())
    }
}

impl Eq for Var {}

impl Hash for Var {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.slot.hash(state);
        for hop in self.path() {
            hop.hash(state);
        }
    }
}

impl Var {
    /// Each hop from the selected instance, in order.
    fn path(&self) -> impl Iterator<Item = &Hop> {
        self.hops.iter().map(|(hop, _)| hop)
    }

    /// The instance the query selects in slot `index`.
    #[must_use]
    pub const fn slot(index: usize) -> Self {
        Self {
            slot: index,
            hops: Vec::new(),
        }
    }

    /// The instance one `hop` away from this one, of a model that is not soft-deletable.
    #[must_use]
    pub fn hop(&self, hop: Hop) -> Self {
        self.hop_to(hop, SoftDelete::NONE)
    }

    /// The instance one `hop` away from this one, of a model soft-deleted as `soft_delete`
    /// says: a query then leaves out the deleted ones it would reach.
    #[must_use]
    pub fn hop_to(&self, hop: Hop, soft_delete: SoftDelete) -> Self {
        let mut hops = self.hops.clone();
        hops.push((hop, soft_delete));
        Self {
            slot: self.slot,
            hops,
        }
    }

    /// The slot of the selected instance this one is, or is reached from.
    #[must_use]
    pub const fn selected(&self) -> usize {
        self.slot
    }

    /// The instance this one was reached from and the hop that reached it, or `None` for a
    /// selected instance.
    #[must_use]
    pub fn reached(&self) -> Option<(Self, Hop)> {
        let ((last, _), before) = self.hops.split_last()?;
        Some((
            Self {
                slot: self.slot,
                hops: before.to_vec(),
            },
            *last,
        ))
    }

    /// How the instance the last hop reached is soft-deleted, or `None` for a selected
    /// instance, which its query knows.
    #[must_use]
    pub fn soft_delete(&self) -> Option<SoftDelete> {
        self.hops.last().map(|(_, soft_delete)| *soft_delete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPLOYEE: Hop = Hop::Relation {
        relation: "employment",
        role: "employee",
    };

    #[test]
    fn a_selected_instance_was_reached_from_nowhere() {
        let root = Var::slot(0);
        assert_eq!(root.selected(), 0);
        assert_eq!(root.reached(), None);
    }

    #[test]
    fn a_hop_leads_to_another_instance_and_back() {
        let root = Var::slot(1);
        let employment = root.hop(EMPLOYEE);
        assert_ne!(employment, root);
        assert_eq!(employment.selected(), 1);
        assert_eq!(employment.reached(), Some((root, EMPLOYEE)));
    }

    #[test]
    fn a_hop_carries_how_what_it_reaches_is_soft_deleted() {
        let marked = SoftDelete {
            own: Some("employment-deleted-at"),
            players: &[],
            inherited: None,
        };
        let root = Var::slot(0);
        assert_eq!(root.soft_delete(), None);
        assert_eq!(root.hop(EMPLOYEE).soft_delete(), Some(SoftDelete::NONE));
        let employment = root.hop_to(EMPLOYEE, marked);
        assert_eq!(employment.soft_delete(), Some(marked));
        assert_eq!(employment.reached(), Some((root.clone(), EMPLOYEE)));
        assert_eq!(employment, root.hop(EMPLOYEE), "the same instance");
    }

    #[test]
    fn two_hops_are_undone_one_at_a_time() {
        let employer = Hop::Player { role: "employer" };
        let employment = Var::slot(0).hop(EMPLOYEE);
        let company = employment.hop(employer);
        assert_eq!(company.reached(), Some((employment, employer)));
    }
}
