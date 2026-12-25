//! [`PlayerId`]: the type a relation's role field holds for the entity that plays the role.

use crate::model::TypeqlEntity;

/// The id of the entity `E`: what a relation model's role field holds for a player that is an
/// `E`.
///
/// `#[derive(Entity)]` implements it for the type of the entity's `#[entity(id)]` field and for
/// nothing else, so a role that names `E` as its player and holds another type does not
/// compile. A subtype has its supertype's id, so the one id type is the `PlayerId` of every
/// entity in a hierarchy, and a role field holds it whichever of them the role names. A
/// hand-written [`TypeqlEntity`] that plays a role implements it for its
/// [`Id`](TypeqlEntity::Id).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not the id of `{E}`, which plays this role",
    label = "a role played by `{E}` holds `{E}`'s id",
    note = "A `#[relation(role({E}))]` field holds the type of `{E}`'s `#[entity(id)]` field: \
            bare for exactly one player, in an `Option` for none or one, in a `BTreeSet` for any \
            number.",
    note = "Change the field's type, or name the entity whose id it holds in `role(...)`."
)]
pub trait PlayerId<E: TypeqlEntity> {}
