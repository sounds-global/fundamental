//! [`Join`]: a selection with one more model joined to it.

use fundamental_core::model::typeql::query::Queryable;

use super::Selection;

/// A [`Selection`] that the model `M` can be joined to, giving the selection with `M` last.
///
/// A query selects at most four models: its root and three joins.
#[diagnostic::on_unimplemented(
    message = "no more models can be joined to this query",
    label = "a query selects at most four models",
    note = "Filter by what a further traversal reaches with `any` instead of joining it."
)]
pub trait Join<M: Queryable>: Selection {
    /// The selection with `M` after the models it already holds.
    type Joined: Selection;
}

impl<A: Queryable, M: Queryable> Join<M> for (A,) {
    type Joined = (A, M);
}

impl<A: Queryable, B: Queryable, M: Queryable> Join<M> for (A, B) {
    type Joined = (A, B, M);
}

impl<A: Queryable, B: Queryable, C: Queryable, M: Queryable> Join<M> for (A, B, C) {
    type Joined = (A, B, C, M);
}
