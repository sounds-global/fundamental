//! [`RowOf`]: a row a query's selection can fill.

use super::TypeqlRow;

/// A [`TypeqlRow`] every field of which is a variable the selection `S` holds.
///
/// `#[derive(TypeqlRow)]` implements it for each `S` that [`Selects`](crate::Selects) the
/// variable of every field, so [`rows`](crate::PendingQuery::rows) takes a row only for a
/// query that answers all of it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` reads a variable this query does not select",
    label = "a field of the row is named after no selected variable",
    note = "each field of a `#[derive(TypeqlRow)]` struct is read from the variable of its own \
            name, or the one `#[row(variable = \"…\")]` names; the query answers only the \
            variables of its last `select` or `reduce`"
)]
pub trait RowOf<S>: TypeqlRow {}
