//! [`FieldHandle`]: the typed fields of one model, as a query's closures see them.

use super::{Queryable, Var};

/// The handle a query hands its closures for one model: a field accessor for each attribute
/// the model owns, and a method for each role that leads on from it.
///
/// `#[derive(Entity)]` and `#[derive(Relation)]` generate one for their model. It cannot be
/// named, only reached as [`Queryable::Fields`].
pub trait FieldHandle: Sized {
    /// The model whose fields these are.
    type Model: Queryable<Fields = Self>;

    /// The handle on the instance `var` stands for.
    fn at(var: Var) -> Self;
}
