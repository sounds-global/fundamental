//! [`RelationPlayers`]: the players that identify one relation.

use std::marker::PhantomData;

use fundamental_core::model::TypeqlRelation;
use fundamental_core::model::typeql::{OwnedField, RoleHandle, Value};

use crate::relation_ops;

/// The players of one relation `R`, role by role: what a relation with no key of its own is
/// identified by.
///
/// A role is named as the model's field that declares it, on the struct of the model's roles
/// the closure is handed, and takes the id of the entity that plays it: a role `R` does not
/// relate, or an id of another type than the role's field holds, does not compile. A role with
/// several players is named once for each. The set is complete: it stands for the relation
/// with exactly these players and no other.
///
/// ```
/// use fundamental_macros::{Entity, Relation};
/// use fundamental_typeql::RelationPlayers;
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employee))]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employer))]
/// struct Company {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
///     #[relation(role(Company))]
///     employer: String,
///     since: i64,
/// }
///
/// let players = RelationPlayers::<Employment>::new()
///     .player(|roles| roles.employee, &"ada".to_owned())
///     .player(|roles| roles.employer, &"acme".to_owned());
/// assert_eq!(players.len(), 2);
///
/// let employment = Employment {
///     employee: "ada".to_owned(),
///     employer: "acme".to_owned(),
///     since: 1843,
/// };
/// assert_eq!(RelationPlayers::of(&employment), players);
/// ```
///
/// A role of another relation is no field of the roles a closure is handed:
///
/// ```compile_fail
/// # use fundamental_macros::{Entity, Relation};
/// # use fundamental_typeql::RelationPlayers;
/// # #[derive(Entity)]
/// # #[entity(plays(Employment::employee))]
/// # struct Person { #[entity(id)] id: String }
/// # #[derive(Relation)]
/// # struct Employment { #[relation(role(Person))] employee: String }
/// let players = RelationPlayers::<Employment>::new().player(|roles| roles.spouse, &"ada".to_owned());
/// ```
#[must_use]
pub struct RelationPlayers<R> {
    players: Vec<(String, Value)>,
    /// `fn() -> R`, so the relation's type cannot change the players' auto traits.
    relation: PhantomData<fn() -> R>,
}

impl<R: TypeqlRelation> RelationPlayers<R> {
    /// No player yet.
    pub const fn new() -> Self {
        Self {
            players: Vec::new(),
            relation: PhantomData,
        }
    }

    /// The players `relation` holds.
    pub fn of(relation: &R) -> Self {
        Self {
            players: relation_ops::pairs_of(relation),
            relation: PhantomData,
        }
    }

    /// Adds the entity with `id` as a player of the role `role` picks of the model's.
    pub fn player<Id: OwnedField>(
        mut self,
        role: impl FnOnce(&R::Roles) -> RoleHandle<Id>,
        id: &Id,
    ) -> Self {
        let role = role(&R::Roles::default()).player().role;
        self.players.push((role.to_owned(), id.to_value()));
        self
    }

    /// How many players are named.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.players.len()
    }

    /// Whether no player is named.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.players.is_empty()
    }

    /// Each player's role and id, in the order they were added.
    pub(crate) fn pairs(&self) -> &[(String, Value)] {
        &self.players
    }
}

impl<R: TypeqlRelation> Default for RelationPlayers<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R> Clone for RelationPlayers<R> {
    fn clone(&self) -> Self {
        Self {
            players: self.players.clone(),
            relation: PhantomData,
        }
    }
}

impl<R> PartialEq for RelationPlayers<R> {
    fn eq(&self, other: &Self) -> bool {
        self.players == other.players
    }
}

impl<R: TypeqlRelation> std::fmt::Debug for RelationPlayers<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelationPlayers")
            .field("relation", &R::TYPE.label)
            .field("players", &self.players)
            .finish()
    }
}
