//! The [`TypeqlRelation`] extension trait.

use super::{BoundTo, TypeqlDb};
use crate::Model;
use crate::model::typeql::{
    AttributeType, DecodeRefusal, OwnedValues, RelationType, RolePlayer, RolePlayers, Value,
};

/// Extension trait for models stored as TypeDB relations.
///
/// A relation model holds, for each role, the id of every entity that plays it, and beside
/// them the attributes the relation owns. It is identified by its players, unless one of its
/// attributes is its [`KEY`](Self::KEY).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB relation",
    label = "missing TypeDB relation implementation",
    note = "Use `#[derive(Relation)]`, with at least one `#[relation(role(Player))]` field."
)]
pub trait TypeqlRelation: BoundTo<TypeqlDb> + Model + Sized {
    /// The relation type as TypeQL declares it.
    const TYPE: RelationType;

    /// The attribute type each of this relation's owned fields is stored under, in field order.
    /// One of the relation's own is listed here alone; a shared one is listed by every model
    /// that owns it.
    const ATTRIBUTES: &'static [AttributeType];

    /// The name of the model's field that declares each role, in the order of
    /// [`TYPE`](Self::TYPE)'s roles. An entity names a role it plays by this field.
    const ROLE_FIELDS: &'static [&'static str];

    /// Who plays each role, in the order of [`TYPE`](Self::TYPE)'s roles: the entity type, and
    /// the `@key` attribute type one of its instances is matched by.
    const PLAYERS: &'static [RolePlayer];

    /// The label of the attribute type that identifies one relation, when the model has an id
    /// of its own. `None` for a relation identified by its players alone.
    const KEY: Option<&'static str>;

    /// Calls `visit` with the id of every player of this relation, each under its role's name:
    /// one per required role, none or one per `Option`, one per member of a set.
    fn each_player(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// Calls `visit` with every attribute value this relation owns, each under its attribute
    /// type's label: one per required field, none or one per `Option`, one per member of a set.
    fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// The relation of the players and the attribute values read for one instance.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when a required player or value is missing, a single field has
    /// several, or an id or a value is not what its field holds.
    fn from_parts(players: RolePlayers, owned: OwnedValues) -> Result<Self, DecodeRefusal>;

    /// The domain this model belongs to (the named connection it is routed to).
    const DOMAIN: &'static str = "default";
}
