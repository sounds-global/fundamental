//! The [`TypeqlAttribute`] trait.

use crate::model::typeql::AttributeType;

/// A Rust type that stands for one TypeDB attribute type, shared by every model that owns it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB attribute",
    label = "missing TypeDB attribute implementation",
    note = "Use `#[derive(Attribute)]` on a newtype over the attribute's value."
)]
pub trait TypeqlAttribute {
    /// The attribute type as TypeQL declares it.
    const TYPE: AttributeType;

    /// The attribute types this one is a subtype of, nearest first, up to the root. Empty for a
    /// type with no supertype. A schema that declares [`TYPE`](Self::TYPE) declares these too.
    const ANCESTORS: &'static [AttributeType] = &[];

    /// The label the type had before it was renamed, which the next migration reads:
    /// `#[attribute(was = "…")]`.
    const WAS: Option<&'static str> = None;
}
