//! [`ByKey`]: the identity of a relation that has a key of its own.

use core::marker::PhantomData;

use super::{KeyIdentity, OwnedField};

/// The [`Identity`](crate::model::TypeqlRelation::Identity) of a relation model with a
/// `#[relation(id)]` field of type `Id`: one instance is addressed by that key, and several may
/// have the same players.
///
/// It is a marker and is never built: a repository reads the key's type from it, so
/// `find(&id)` takes exactly the type of the model's id field.
///
/// ```
/// use fundamental_core::model::typeql::{ByKey, KeyIdentity};
///
/// fn key_of<I: KeyIdentity>() -> &'static str {
///     core::any::type_name::<I::Id>()
/// }
/// assert_eq!(key_of::<ByKey<i64>>(), "i64");
/// ```
#[derive(Debug)]
pub struct ByKey<Id> {
    /// `fn() -> Id`, so the key's type cannot change the marker's auto traits.
    key: PhantomData<fn() -> Id>,
}

impl<Id: OwnedField> KeyIdentity for ByKey<Id> {
    type Id = Id;
}
