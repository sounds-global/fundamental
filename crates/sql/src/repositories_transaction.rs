use fundamental_core::model::SqlDb;
use fundamental_db::{KeyedRepositoryTransaction, RepositoryTransaction};
use sqlx::{Encode, Postgres, Type};

use crate::{SqlTransaction, Stored};

/// The transaction [`Repositories::transaction`](crate::Repositories::transaction) lends: it hands
/// out each model's row operations.
pub trait RepositoriesTransaction {
    /// The operations on `M`'s rows inside this transaction.
    fn rows<M: Stored>(&mut self) -> &mut impl RepositoryTransaction<M, SqlDb, Id = M::Id>;

    /// [`rows`](Self::rows), with the operations that address a row by its id, which a model
    /// keyed by one column has.
    fn keyed_rows<M>(&mut self) -> &mut impl KeyedRepositoryTransaction<M, SqlDb, Id = M::Id>
    where
        M: Stored,
        M::Id: for<'q> Encode<'q, Postgres> + Type<Postgres>;
}

impl RepositoriesTransaction for SqlTransaction {
    fn rows<M: Stored>(&mut self) -> &mut impl RepositoryTransaction<M, SqlDb, Id = M::Id> {
        self
    }

    fn keyed_rows<M>(&mut self) -> &mut impl KeyedRepositoryTransaction<M, SqlDb, Id = M::Id>
    where
        M: Stored,
        M::Id: for<'q> Encode<'q, Postgres> + Type<Postgres>,
    {
        self
    }
}
