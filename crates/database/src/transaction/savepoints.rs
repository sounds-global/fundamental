//! [`Savepoints`]: the capability of rolling back part of a transaction.

use super::TransactionScope;
use crate::DatabaseResult;
use fundamental_core::model::Database;

/// A transaction scope whose engine keeps savepoints.
///
/// A capability, not part of every transaction: an engine without savepoints does not implement
/// it, so asking it for one does not compile.
pub trait Savepoints<D>: TransactionScope<D>
where
    D: Database,
{
    /// Creates a savepoint within the transaction.
    fn savepoint(&mut self, name: &str) -> impl Future<Output = DatabaseResult<()>> + Send;

    /// Rolls back to a savepoint.
    fn rollback_to_savepoint(
        &mut self,
        name: &str,
    ) -> impl Future<Output = DatabaseResult<()>> + Send;

    /// Releases a savepoint.
    fn release_savepoint(&mut self, name: &str) -> impl Future<Output = DatabaseResult<()>> + Send;
}
