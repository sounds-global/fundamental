//! Transaction-begin abstraction.

use super::{DatabaseResult, Transaction, TransactionOptions};
use fundamental_core::model::Database;

/// Trait for types that can begin transactions.
///
/// There is no default isolation level: a bare `BEGIN` inherits the server's, which differs
/// between engines and deployments.
pub trait Transactional<D>: Send + Sync
where
    D: Database,
{
    /// The transaction type.
    type Transaction: Transaction<D>;

    /// The isolation levels this engine offers.
    ///
    /// The engine's own type, so a level it does not have cannot be asked of it: the SQL wire
    /// names [`IsolationLevel`](super::IsolationLevel), and an engine with one level names a
    /// type with one value.
    type Isolation: Send;

    /// Begins a new transaction with `options`.
    ///
    /// The one required form; [`begin`](Self::begin) is expressed in terms of it.
    fn begin_with(
        &self,
        options: TransactionOptions<Self::Isolation>,
    ) -> impl Future<Output = DatabaseResult<Self::Transaction>> + Send;

    /// Begins a new read-write transaction at `level`.
    fn begin(
        &self,
        level: Self::Isolation,
    ) -> impl Future<Output = DatabaseResult<Self::Transaction>> + Send {
        self.begin_with(TransactionOptions::new(level))
    }
}
