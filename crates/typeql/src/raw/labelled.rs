//! [`Labelled`]: a Rust type that stands for one name of the schema.

use fundamental_core::model::TypeqlAttribute;
use fundamental_core::model::typeql::AttributeType;
use fundamental_core::model::typeql::query::Queryable;

use crate::{Concept, Query, TypeqlFunction};

/// A Rust type `typeql!` can write as `{Type}`: an entity or a relation model, a
/// `#[derive(Attribute)]` type, or a `#[typeql::function]`.
///
/// `K` only tells the three apart and is always inferred: [`Concept`] for a model,
/// [`AttributeType`] for an attribute type, [`Query`] for a function.
///
/// ```
/// use fundamental_macros::{Attribute, Entity};
/// use fundamental_typeql::Labelled;
///
/// #[derive(Attribute, Debug, Clone, PartialEq)]
/// struct Email(String);
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     email: Email,
/// }
///
/// assert_eq!(<Person as Labelled<_>>::LABEL, "person");
/// assert_eq!(<Email as Labelled<_>>::LABEL, "email");
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` names nothing in a TypeDB schema",
    label = "not a TypeDB model, attribute type or function",
    note = "`{{Type}}` in `typeql!` takes a `#[derive(Entity)]`, `#[derive(Relation)]` or \
            `#[derive(Attribute)]` type, or a `#[typeql::function]`; a value is bound where a \
            value may stand, as in `$n == {{name}}`"
)]
pub trait Labelled<K> {
    /// The label of the type, or the name of the function.
    const LABEL: &'static str;
}

impl<M: Queryable> Labelled<Concept> for M {
    const LABEL: &'static str = M::LABEL;
}

impl<A: TypeqlAttribute> Labelled<AttributeType> for A {
    const LABEL: &'static str = A::TYPE.label;
}

impl<F: TypeqlFunction> Labelled<Query> for F {
    const LABEL: &'static str = F::NAME;
}
