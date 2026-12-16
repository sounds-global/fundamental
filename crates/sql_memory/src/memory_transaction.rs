use std::any::TypeId;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use fundamental_core::model::{LeadingKeyAddressed, Satisfied, SqlDb};
use fundamental_db::{
    DatabaseError, DatabaseResult, FilterValue, KeyedRepository as _, KeyedRepositoryTransaction,
    QueryBuilder, QueryExecutor as _, Repository as _, RepositorySoftDelete as _,
    RepositoryTransaction, RepositoryTransactionAggregate, RepositoryTransactionQuery,
    RepositoryTransactionSoftDelete, Transaction, TransactionScope,
};
use fundamental_sql::sqlx::{Encode, Postgres, Type};
use fundamental_sql::{RepositoriesTransaction, Stored};
use tracing::{Span, field::Empty, instrument};

use crate::memory_database::{Row, Snapshot};
use crate::{Held, MemoryDatabase, MemoryRepository};

/// A transaction on a [`MemoryDatabase`], opened by [`Transactional::begin`](fundamental_db::Transactional::begin).
///
/// Its writes are its own until [`commit`](Transaction::commit) makes them every clone's in one
/// step; [`rollback`](Transaction::rollback), or dropping it uncommitted, discards them. Reads
/// inside it see its own writes. A row is written, read and queried as [`MemoryRepository`] does,
/// and what that refuses is refused here with the same error.
///
/// Every level is kept as `SERIALIZABLE`: a model's rows are read at the transaction's first use
/// of that model, and the commit is refused, retryably, when a model it used was written outside
/// it since. Savepoints are refused.
pub struct MemoryTransaction {
    database: MemoryDatabase,
    staged: MemoryDatabase,
    read: HashMap<TypeId, Box<dyn Snapshot>>,
    read_only: bool,
}

impl MemoryTransaction {
    pub(crate) fn new(database: MemoryDatabase, read_only: bool) -> Self {
        Self {
            database,
            staged: MemoryDatabase::new(),
            read: HashMap::new(),
            read_only,
        }
    }

    /// The repository of `M`'s rows as this transaction holds them, read on its first use.
    fn repository<M: Held>(&mut self) -> MemoryRepository<M> {
        if let Entry::Vacant(entry) = self.read.entry(TypeId::of::<M>()) {
            let rows = self.database.rows::<M>();
            self.staged
                .with_rows(|held: &mut Vec<Row<M>>| held.clone_from(&rows));
            entry.insert(Box::new(rows));
        }
        self.staged.repository()
    }

    /// The repository of `M`'s rows, to write through.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Query`] when the transaction was opened read-only.
    fn writing<M: Held>(&mut self) -> DatabaseResult<MemoryRepository<M>> {
        if self.read_only {
            return Err(DatabaseError::query(format!(
                "cannot write `{}` in a read-only transaction",
                M::TABLE
            )));
        }
        Ok(self.repository())
    }
}

impl std::fmt::Debug for MemoryTransaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryTransaction")
            .field("tables", &self.read.len())
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

impl RepositoriesTransaction for MemoryTransaction {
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

impl Transaction<SqlDb> for MemoryTransaction {
    /// Makes this transaction's writes every clone's, in one step.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Transaction`], retryable, when a model this transaction used was written
    /// outside it since; nothing is written then.
    async fn commit(self) -> DatabaseResult<()> {
        self.database.commit(&self.staged, &self.read)
    }

    /// Discards this transaction's writes.
    async fn rollback(self) -> DatabaseResult<()> {
        Ok(())
    }
}

impl TransactionScope<SqlDb> for MemoryTransaction {
    /// Refused: the memory database keeps no savepoints.
    async fn savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }

    /// Refused: the memory database keeps no savepoints.
    async fn rollback_to_savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }

    /// Refused: the memory database keeps no savepoints.
    async fn release_savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }
}

impl<M: Held> RepositoryTransaction<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync,
{
    type Id = M::Id;

    async fn insert(&mut self, model: &M) -> DatabaseResult<M> {
        self.writing::<M>()?.insert(model).await
    }

    async fn update(&mut self, model: &M) -> DatabaseResult<M> {
        self.writing::<M>()?.update(model).await
    }

    async fn upsert(&mut self, model: &M) -> DatabaseResult<M> {
        self.writing::<M>()?.upsert(model).await
    }

    async fn insert_if_absent(&mut self, model: &M) -> DatabaseResult<Option<M>> {
        match self.writing::<M>()?.insert(model).await {
            Ok(stored) => Ok(Some(stored)),
            Err(DatabaseError::ConstraintViolation { constraint, .. })
                if constraint == format!("{}_pkey", M::TABLE) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

impl<M: Held> KeyedRepositoryTransaction<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync + for<'q> Encode<'q, Postgres> + Type<Postgres>,
{
    async fn find(&mut self, id: &Self::Id) -> DatabaseResult<Option<M>> {
        self.repository::<M>().find(id).await
    }

    async fn find_required(&mut self, id: &Self::Id) -> DatabaseResult<M> {
        self.repository::<M>().find_required(id).await
    }

    async fn exists(&mut self, id: &Self::Id) -> DatabaseResult<bool> {
        self.repository::<M>().exists(id).await
    }

    async fn delete(&mut self, id: &Self::Id) -> DatabaseResult<bool> {
        self.writing::<M>()?.delete(id).await
    }
}

impl<M: Held> RepositoryTransactionQuery<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync,
{
    #[instrument(level = "debug", skip(self, query), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME, rows = Empty), err(Debug))]
    async fn query_where<State>(
        &mut self,
        query: &QueryBuilder<M, SqlDb, State>,
    ) -> DatabaseResult<Vec<M>>
    where
        LeadingKeyAddressed<M, SqlDb, State>: Satisfied,
    {
        let rows = self.repository::<M>().execute(query).await?;
        Span::current().record("rows", rows.len());
        Ok(rows)
    }

    #[instrument(level = "debug", skip(self, query), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME, affected = Empty), err(Debug))]
    async fn delete_where<State>(
        &mut self,
        query: &QueryBuilder<M, SqlDb, State>,
    ) -> DatabaseResult<u64>
    where
        LeadingKeyAddressed<M, SqlDb, State>: Satisfied,
    {
        let affected = self.writing::<M>()?.delete_where(query).await?;
        Span::current().record("affected", affected);
        Ok(affected)
    }

    /// Refused, as [`MemoryRepository`] refuses it.
    #[instrument(level = "debug", skip(self, query, updates), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME, columns = updates.len()), err(Debug))]
    async fn update_where<State>(
        &mut self,
        query: &QueryBuilder<M, SqlDb, State>,
        updates: &[(String, FilterValue)],
    ) -> DatabaseResult<u64>
    where
        LeadingKeyAddressed<M, SqlDb, State>: Satisfied,
    {
        // The outer repository: a refusal reads no table, so it cannot make the commit conflict.
        self.database
            .repository::<M>()
            .update_where(query, updates)
            .await
    }
}

impl<M: Held> RepositoryTransactionAggregate<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync,
{
    #[instrument(level = "debug", skip(self), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME, count = Empty), err(Debug))]
    async fn count(&mut self) -> DatabaseResult<u64> {
        // Not `repository.count`: a query that pins no key is refused for most models.
        let count = self.repository::<M>().live_count();
        Span::current().record("count", count);
        Ok(count)
    }

    #[instrument(level = "debug", skip(self, query), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    async fn count_where<State>(
        &mut self,
        query: &QueryBuilder<M, SqlDb, State>,
    ) -> DatabaseResult<u64>
    where
        LeadingKeyAddressed<M, SqlDb, State>: Satisfied,
    {
        self.repository::<M>().count(query).await
    }
}

impl<M: Held> RepositoryTransactionSoftDelete<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync + for<'q> Encode<'q, Postgres> + Type<Postgres>,
{
    #[instrument(skip(self, id), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    async fn soft_delete(&mut self, id: &Self::Id) -> DatabaseResult<bool> {
        self.writing::<M>()?.soft_delete(id).await
    }

    #[instrument(skip(self, id), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    async fn restore(&mut self, id: &Self::Id) -> DatabaseResult<bool> {
        self.writing::<M>()?.restore(id).await
    }

    #[instrument(level = "debug", skip(self, id), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    async fn find_with_deleted(&mut self, id: &Self::Id) -> DatabaseResult<Option<M>> {
        self.repository::<M>().find_with_deleted(id).await
    }

    #[instrument(skip(self, id), fields(op = "tx", table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    async fn purge(&mut self, id: &Self::Id) -> DatabaseResult<bool> {
        self.writing::<M>()?.purge(id).await
    }
}

fn no_savepoints(name: &str) -> DatabaseError {
    DatabaseError::query(format!(
        "the memory database keeps no savepoints: `{name}` was not opened"
    ))
}
