//! [`BackendTransaction`]: one open transaction of a [`Backend`](crate::Backend).

use async_trait::async_trait;

use crate::{Answer, Query, TypeqlResult};

/// One open transaction, under the seam.
///
/// Dropped without [`commit`](Self::commit), it is rolled back.
#[async_trait]
pub trait BackendTransaction: Send {
    /// Runs `query` and reads its whole answer.
    ///
    /// The values of [`Query::bindings`] travel beside the text of [`Query::to_typeql`], never
    /// inside it.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) classified by the engine's error code. After a
    /// failed write the transaction is closed, and only rolling it back is left.
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer>;

    /// Commits what the transaction wrote, and ends it.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError): the constraints checked at commit (a missing key,
    /// a cardinality) or a conflict with a transaction that committed first.
    async fn commit(self: Box<Self>) -> TypeqlResult<()>;

    /// Discards what the transaction wrote, and ends it.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) when the engine could not be told.
    async fn rollback(self: Box<Self>) -> TypeqlResult<()>;

    /// Ends a transaction that wrote nothing and is not to be committed: a read one.
    ///
    /// TypeDB refuses to roll a read transaction back (`TSV3`), since there is nothing to
    /// discard, so one is closed instead. The default drops the transaction, which ends it;
    /// an engine that can be told overrides it.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) when the engine could not be told.
    async fn close(self: Box<Self>) -> TypeqlResult<()> {
        Ok(())
    }
}
