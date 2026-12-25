//! [`FunctionType`]: a Rust type a function can return.

use fundamental_core::model::typeql::query::Queryable;
use fundamental_core::model::typeql::{OwnedField, Value};

use crate::{Column, Concept};

/// A Rust type a `#[typeql::function]` can return, and the TypeQL type its signature names
/// for it.
///
/// - A plain value (`i64`, `String`, `bool`, …) is its value type: `integer`, `string`, ….
/// - A `#[derive(Attribute)]` newtype is its attribute type's label.
/// - An entity or a relation model is its label.
///
/// `K` is the [`Column`] kind and is always inferred.
///
/// ```
/// use fundamental_macros::{Attribute, Entity};
/// use fundamental_typeql::FunctionType;
///
/// #[derive(Attribute, Debug, Clone, PartialEq)]
/// struct Email(String);
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// assert_eq!(<i64 as FunctionType<_>>::TYPE, "integer");
/// assert_eq!(<Email as FunctionType<_>>::TYPE, "email");
/// assert_eq!(<Person as FunctionType<_>>::TYPE, "person");
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no TypeQL type a function can return",
    label = "not a value, an attribute type or a model",
    note = "a `#[typeql::function]` returns a type a model field can be (`String`, `i64`, \
            `bool`, a `#[derive(Attribute)]` newtype, …) or a `#[derive(Entity)]` or \
            `#[derive(Relation)]` model; wrapped in `Stream<…>` for many, `Option<…>` for one \
            that may be missing, and a tuple for several at once"
)]
pub trait FunctionType<K>: Column<K> {
    /// The type as the function's signature names it.
    const TYPE: &'static str;
}

impl<T: OwnedField> FunctionType<Value> for T {
    const TYPE: &'static str = match T::SHARED {
        Some(attribute) => attribute.label,
        None => T::VALUE_TYPE.as_typeql(),
    };
}

impl<M: Queryable> FunctionType<Concept> for M {
    const TYPE: &'static str = M::LABEL;
}
