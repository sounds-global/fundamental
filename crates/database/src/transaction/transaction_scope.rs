//! [`TransactionScope`]: what may be done inside a transaction without ending it.

use fundamental_core::model::Database;

/// The part of a transaction that works inside it: through
/// [`RepositoryTransaction`](crate::RepositoryTransaction), typed reads and writes, and on an
/// engine that keeps them, [`Savepoints`](crate::Savepoints).
///
/// Split from [`Transaction`](crate::Transaction) so a handle can be lent to code that must
/// not end the transaction. It has no method of its own: what a scope can do is said by the
/// capability traits built on it, so an engine implements only those it can honour.
pub trait TransactionScope<D>: Send + Sync
where
    D: Database,
{
}
