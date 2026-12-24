//! The [`TypeqlRelation`] extension trait.

use super::{BoundTo, TypeqlDb};
use crate::Model;
use crate::model::typeql::{AttributeType, RelationType};

/// Extension trait for models stored as TypeDB relations.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB relation",
    label = "missing TypeDB relation implementation",
    note = "Use `#[derive(Relation)]`, with at least one `#[relation(role)]` field."
)]
pub trait TypeqlRelation: BoundTo<TypeqlDb> + Model {
    /// The relation type as TypeQL declares it.
    const TYPE: RelationType;

    /// The attribute types this relation's own fields declare, each owned by it alone.
    const ATTRIBUTES: &'static [AttributeType];

    /// The domain this model belongs to (the named connection it is routed to).
    const DOMAIN: &'static str = "default";
}
