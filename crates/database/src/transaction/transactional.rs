//! Transaction-begin abstraction.

use super::{DatabaseResult, Isolated, Transaction, TransactionOptions};

/// Trait for types that can begin transactions.
///
/// There is no default isolation level: a bare `BEGIN` inherits the server's, which differs
/// between engines and deployments. The levels are the database's own,
/// [`Isolated::Isolation`]: the SQL wire names [`IsolationLevel`](super::IsolationLevel), and
/// an engine with one level names a type with one value.
pub trait Transactional<D>: Send + Sync
where
    D: Isolated,
{
    /// The transaction type.
    type Transaction: Transaction<D>;

    /// Begins a new transaction with `options`.
    ///
    /// The one required form; [`begin`](Self::begin) is expressed in terms of it.
    fn begin_with(
        &self,
        options: TransactionOptions<D::Isolation>,
    ) -> impl Future<Output = DatabaseResult<Self::Transaction>> + Send;

    /// Begins a new read-write transaction at `level`.
    fn begin(
        &self,
        level: D::Isolation,
    ) -> impl Future<Output = DatabaseResult<Self::Transaction>> + Send {
        self.begin_with(TransactionOptions::new(level))
    }
}
