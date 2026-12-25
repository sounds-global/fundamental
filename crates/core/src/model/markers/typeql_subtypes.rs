//! The [`TypeqlSubtypes`] trait.

use super::TypeqlEntity;
use crate::model::typeql::{DecodeRefusal, EntityType, OwnedValues};

/// A closed choice of the entity types under one supertype, which a read of the supertype is
/// decoded into.
///
/// A TypeDB query on a type returns the instances of its subtypes too. An enum with one variant
/// for each type it expects, which holds that type's model, takes each instance as the variant
/// of its exact type.
///
/// Subtypes are open: another crate, or the database itself, may hold a subtype this choice
/// does not list, and nothing can check that while the crate compiles. Such an instance is
/// refused when it is read, with [`DecodeRefusal::UnlistedType`], which names its type.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a choice of TypeDB subtypes",
    label = "missing TypeDB subtypes implementation",
    note = "Use `#[derive(Subtypes)]` on an enum with `#[subtypes(of = Supertype)]`, whose \
            variants each hold one `#[derive(Entity)]` subtype."
)]
pub trait TypeqlSubtypes: Sized {
    /// The supertype: every variant holds this type or a subtype of it.
    type Of: TypeqlEntity;

    /// The exact entity type of each variant, in the order the variants are declared.
    const VARIANTS: &'static [EntityType];

    /// The variant for an instance whose exact type is labelled `label`, of the attribute
    /// values read for it.
    ///
    /// # Errors
    /// [`DecodeRefusal::UnlistedType`] when no variant holds the type labelled `label`, and any
    /// other [`DecodeRefusal`] when the values are not that variant's model.
    fn from_owned(label: &str, owned: &mut OwnedValues) -> Result<Self, DecodeRefusal>;
}
