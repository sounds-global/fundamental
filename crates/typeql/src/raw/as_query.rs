//! [`AsQuery`]: what can be run as a query.

use super::Unchecked;
use crate::{Query, TypeqlResult};

/// What a pool or a transaction runs: a plain [`Query`], or the
/// [`TypedQuery`](crate::TypedQuery) that `typeql!` makes.
pub trait AsQuery {
    /// The variables the query's rows hold, as a type that implements
    /// [`Selects`](crate::Selects) for each; [`Unchecked`] when they are not known.
    type Selected;

    /// The variables the query's rows hold, in the order the query selects them, when that
    /// is known: the order a tuple is read in.
    fn selection(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// The query to run.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidQuery`](crate::TypeqlError::InvalidQuery) when a label written
    /// into the query cannot be one.
    fn checked(&self) -> TypeqlResult<&Query>;
}

impl AsQuery for Query {
    type Selected = Unchecked;

    fn checked(&self) -> TypeqlResult<&Query> {
        Ok(self)
    }
}
