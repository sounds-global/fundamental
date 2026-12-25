//! The [`TypeqlEntity`] extension trait.

use super::{BoundTo, TypeqlDb};
use crate::Model;
use crate::model::typeql::{AttributeType, DecodeRefusal, EntityType, OwnedValues, Value};

/// Extension trait for models stored as TypeDB entities.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB entity",
    label = "missing TypeDB entity implementation",
    note = "Use `#[derive(Entity)]`, with one `#[entity(id)]` field."
)]
pub trait TypeqlEntity: BoundTo<TypeqlDb> + Model + Sized {
    /// The type of this entity's id, stored as its `@key` attribute.
    type Id;

    /// Returns a reference to this entity's id.
    fn id(&self) -> &Self::Id;

    /// The entity type as TypeQL declares it.
    const TYPE: EntityType;

    /// The attribute type each of this entity's fields is stored under, in field order. One of
    /// the entity's own is listed here alone; a shared one, declared by a
    /// [`TypeqlAttribute`](super::TypeqlAttribute), is listed by every model that owns it.
    const ATTRIBUTES: &'static [AttributeType];

    /// Calls `visit` with every attribute value this entity owns, each under its attribute
    /// type's label: one per required field, none or one per `Option`, one per member of a set.
    fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// The entity of the attribute values read for one instance.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when a required value is missing, a single field owns several, or a
    /// value is not what its field holds.
    fn from_owned(owned: OwnedValues) -> Result<Self, DecodeRefusal>;

    /// The domain this model belongs to (the named connection it is routed to).
    const DOMAIN: &'static str = "default";
}
