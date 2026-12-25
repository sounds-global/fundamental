//! [`RoleHandle`]: one role of a relation model, typed by the id its players are found by.

use core::fmt;
use core::marker::PhantomData;

use super::RolePlayer;

/// One role of a relation model, as a repository's closures name it: which role, who plays it,
/// and in `Id` the type of the id a player is found by.
///
/// `#[derive(Relation)]` generates a struct with one for each role field, reached as the
/// model's [`Roles`](crate::model::TypeqlRelation::Roles). A repository hands that struct to a
/// closure, so a role is named as the model's field and a role the relation does not have, or an
/// id of another type, does not compile.
///
/// ```
/// use fundamental_core::model::typeql::{RoleHandle, RolePlayer};
///
/// let employee: RoleHandle<String> = RoleHandle::new(RolePlayer {
///     role: "employee",
///     relation: "employment",
///     is_abstract: false,
///     entity: "person",
///     key: "person-id",
/// });
/// assert_eq!(employee.player().role, "employee");
/// ```
pub struct RoleHandle<Id> {
    player: RolePlayer,
    /// `fn() -> Id`, so the id's type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> Id>,
}

impl<Id> RoleHandle<Id> {
    /// The handle on the role `player` describes.
    #[must_use]
    pub const fn new(player: RolePlayer) -> Self {
        Self {
            player,
            holds: PhantomData,
        }
    }

    /// The role, the entity type that plays it and the attribute a player is found by.
    #[must_use]
    pub const fn player(&self) -> RolePlayer {
        self.player
    }
}

impl<Id> Clone for RoleHandle<Id> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Id> Copy for RoleHandle<Id> {}

impl<Id> fmt::Debug for RoleHandle<Id> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoleHandle")
            .field("player", &self.player)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_is_copied_whatever_its_id_is_and_names_its_role() {
        struct NotCopy;
        let handle: RoleHandle<NotCopy> = RoleHandle::new(RolePlayer {
            role: "employee",
            relation: "employment",
            is_abstract: false,
            entity: "person",
            key: "person-id",
        });
        let copy = handle;
        assert_eq!(handle.player(), copy.player());
        assert_eq!(handle.player().relation, "employment");
        assert!(alloc::format!("{handle:?}").contains("employee"));
    }
}
