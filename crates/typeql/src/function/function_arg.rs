//! [`FunctionArg`]: a Rust type a function can take.

use fundamental_core::model::TypeqlEntity;
use fundamental_core::model::typeql::{OwnedField, Value};

use super::FunctionCall;
use crate::Concept;

/// A Rust type a `#[typeql::function]` can take, the TypeQL type its signature names for it,
/// and how a call hands a value of it over.
///
/// - A plain value (`i64`, `String`, …) is its value type, and is bound.
/// - A `#[derive(Attribute)]` newtype is its attribute type: the call matches the attribute
///   that holds the value.
/// - An entity model is its entity type: the call matches the entity by its key.
///
/// `K` only tells a value from an entity and is always inferred.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no TypeQL type a function can take",
    label = "not a value, an attribute type or an entity",
    note = "an argument of a `#[typeql::function]` is a type a model field can be (`String`, \
            `i64`, `bool`, a `#[derive(Attribute)]` newtype, …) or a `#[derive(Entity)]` model, \
            or a reference to one"
)]
pub trait FunctionArg<K> {
    /// The type as the function's signature names it.
    const TYPE: &'static str;

    /// Hands this value to `call` as its next argument.
    fn pass(&self, call: FunctionCall) -> FunctionCall;
}

impl<T: OwnedField> FunctionArg<Value> for T {
    const TYPE: &'static str = match T::SHARED {
        Some(attribute) => attribute.label,
        None => T::VALUE_TYPE.as_typeql(),
    };

    fn pass(&self, call: FunctionCall) -> FunctionCall {
        match T::SHARED {
            Some(attribute) => call.attribute(attribute.label, self.to_value()),
            None => call.value(self.to_value()),
        }
    }
}

impl<E> FunctionArg<Concept> for E
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    const TYPE: &'static str = E::TYPE.label;

    fn pass(&self, call: FunctionCall) -> FunctionCall {
        call.entity(
            E::TYPE.label,
            E::TYPE.key_in(E::ANCESTORS),
            self.id().to_value(),
        )
    }
}
