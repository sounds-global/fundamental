//! [`Queryable`]: a model a typed query can filter by and read.

use super::FieldHandle;
use crate::model::typeql::{DecodeRefusal, OwnedValues, RolePlayer, RolePlayers, SoftDelete};

/// A TypeDB model with a typed [`FieldHandle`] on its fields: what a query filters by, traverses and
/// reads.
///
/// `#[derive(Entity)]` and `#[derive(Relation)]` implement it. An entity has no
/// [`PLAYERS`](Self::PLAYERS); a relation is read with the ids of its.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be queried with typed filters",
    label = "no typed field handle",
    note = "Derive `Entity` or `Relation` for `{Self}`: the derive generates its field handle."
)]
pub trait Queryable: Sized {
    /// The handle on this model's fields.
    type Fields: FieldHandle<Model = Self>;

    /// The label of the model's entity or relation type.
    const LABEL: &'static str;

    /// Who plays each role of a relation model, read beside it. Empty for an entity.
    const PLAYERS: &'static [RolePlayer];

    /// Whether the model's type is abstract: no instance is of exactly that type.
    const IS_ABSTRACT: bool = false;

    /// The labels of the types the model's type is a subtype of, nearest first.
    const SUPERTYPES: &'static [&'static str] = &[];

    /// How an instance of the model is soft-deleted, which a query hides it by.
    const SOFT_DELETE: SoftDelete = SoftDelete::NONE;

    /// The model of the players and the attribute values read for one instance.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when what was read is not the model.
    fn from_parts(players: RolePlayers, owned: OwnedValues) -> Result<Self, DecodeRefusal>;
}
