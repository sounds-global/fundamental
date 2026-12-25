//! [`QueryExecutor`]: what a query can be run on.

use super::{AsQuery, PendingQuery};
use crate::{TypeqlPool, TypeqlTransaction};

/// What runs a query: a [`TypeqlPool`], in a transaction of its own, or a
/// [`TypeqlTransaction`].
///
/// Code that runs queries and does not care which takes `&impl QueryExecutor`; the functions
/// `#[typeql::function]` generates do.
///
/// ```no_run
/// use fundamental_typeql::{Query, QueryExecutor, TypeqlError, TypeqlPool};
///
/// async fn head_count(on: &impl QueryExecutor) -> Result<usize, TypeqlError> {
///     let query = Query::new("match $p isa person;");
///     Ok(on.query(&query).await?.into_rows().len())
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let on_the_pool = head_count(pool).await?;
/// let inside = pool.transaction(async |tx| head_count(tx).await).await?;
/// # let _ = (on_the_pool, inside);
/// # Ok(())
/// # }
/// ```
pub trait QueryExecutor: Sync {
    /// `query`, about to run here: await it, or read its answer into a type.
    fn query<'a, Q>(&'a self, query: &'a Q) -> PendingQuery<'a, Q::Selected>
    where
        Q: AsQuery + ?Sized;
}

impl QueryExecutor for TypeqlPool {
    fn query<'a, Q>(&'a self, query: &'a Q) -> PendingQuery<'a, Q::Selected>
    where
        Q: AsQuery + ?Sized,
    {
        PendingQuery::on_pool(self, query)
    }
}

impl QueryExecutor for TypeqlTransaction {
    fn query<'a, Q>(&'a self, query: &'a Q) -> PendingQuery<'a, Q::Selected>
    where
        Q: AsQuery + ?Sized,
    {
        PendingQuery::within(self, query)
    }
}
