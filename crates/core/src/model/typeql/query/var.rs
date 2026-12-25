//! [`Var`]: which instance of a query a handle stands for.

use alloc::vec::Vec;

use super::Hop;

/// The instance a handle stands for: one the query selects, or one reached from it.
///
/// A query selects its root entity in slot `0` and each instance joined with it in the next
/// slot. Inside a filter, a traversal reaches further instances, each one [`Hop`] away from the
/// last. A `Var` carries no variable name: the query names its variables when it is lowered, so
/// the same filter always lowers to the same text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Var {
    slot: usize,
    hops: Vec<Hop>,
}

impl Var {
    /// The instance the query selects in slot `index`.
    #[must_use]
    pub const fn slot(index: usize) -> Self {
        Self {
            slot: index,
            hops: Vec::new(),
        }
    }

    /// The instance one `hop` away from this one.
    #[must_use]
    pub fn hop(&self, hop: Hop) -> Self {
        let mut hops = self.hops.clone();
        hops.push(hop);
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
        let (last, before) = self.hops.split_last()?;
        Some((
            Self {
                slot: self.slot,
                hops: before.to_vec(),
            },
            *last,
        ))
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
    fn two_hops_are_undone_one_at_a_time() {
        let employer = Hop::Player { role: "employer" };
        let employment = Var::slot(0).hop(EMPLOYEE);
        let company = employment.hop(employer);
        assert_eq!(company.reached(), Some((employment, employer)));
    }
}
