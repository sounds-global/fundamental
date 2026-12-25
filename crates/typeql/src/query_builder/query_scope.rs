//! [`QueryScope`]: where a typed query runs.

use crate::{Query, Row, TypeqlPool, TypeqlResult, TypeqlTransaction};

/// Where a typed query runs: in a read transaction of its own, or inside one it was given.
#[derive(Clone)]
pub(crate) enum QueryScope<'t> {
    /// In a read transaction of the pool, opened for the one query.
    Pool(TypeqlPool),
    /// Inside this transaction, seeing what it wrote.
    Transaction(&'t TypeqlTransaction),
}

impl QueryScope<'_> {
    /// Runs `query` and reads its rows.
    pub(crate) async fn rows(&self, query: &Query) -> TypeqlResult<Vec<Row>> {
        let answer = match self {
            Self::Transaction(tx) => tx.query(query).await,
            Self::Pool(pool) => pool.read(async |tx| tx.query(query).await).await,
        };
        answer.map(crate::Answer::into_rows)
    }

    /// `pool` or `transaction`, for a `Debug`.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Pool(_) => "pool",
            Self::Transaction(_) => "transaction",
        }
    }
}
