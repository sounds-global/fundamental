use fundamental_core::Model;
use fundamental_core::model::{BoundTo, SqlDb, SqlModel};
use fundamental_db::migration::ModelSchema;
use fundamental_db::{DatabaseError, IsolationLevel, QueryExecutor, Repository};

use crate::{FromRow, RepositoriesTransaction, SqlPool, SqlRepository, SqlTransaction, ToRow};

/// Where code finds each model's repository: a pool in production, a memory database in a test.
///
/// A domain function written over it runs over both, reading and writing in a transaction:
///
/// ```rust
/// use fundamental_db::{
///     DatabaseError, DatabaseResult, IsolationLevel, QueryBuilder as _, QueryExecutor as _,
///     Repository as _, RepositoryTransaction as _,
/// };
/// use fundamental_sql::{Repositories, RepositoriesTransaction as _};
/// use uuid::Uuid;
///
/// #[derive(Clone, fundamental_macros::Model)]
/// #[model(sql, table = "projects")]
/// struct Project {
///     #[model(id)]
///     id: Uuid,
///     name: String,
/// }
///
/// #[derive(Clone, fundamental_macros::Model)]
/// #[model(sql, table = "activities")]
/// struct Activity {
///     #[model(id)]
///     id: Uuid,
///     project: Uuid,
/// }
///
/// async fn all<R: Repositories>(rows: &R) -> DatabaseResult<Vec<Project>> {
///     let projects = rows.repository::<Project>();
///     projects.execute(&projects.query()).await
/// }
///
/// // Both rows are written, or neither is.
/// async fn open<R: Repositories>(
///     rows: &R,
///     project: &Project,
///     activity: &Activity,
/// ) -> Result<(), DatabaseError> {
///     rows.transaction(IsolationLevel::Serializable, async |tx| {
///         tx.rows::<Project>().insert(project).await?;
///         tx.rows::<Activity>().insert(activity).await?;
///         Ok(())
///     })
///     .await
/// }
/// ```
pub trait Repositories: Clone + Send + Sync + 'static {
    /// The repository of `M`'s rows.
    type Repository<M>: Repository<M, SqlDb> + QueryExecutor<M, SqlDb> + Clone + Send + Sync
    where
        M: Stored;

    /// The repository of `M`'s rows.
    fn repository<M: Stored>(&self) -> Self::Repository<M>;

    /// The transaction [`transaction`](Self::transaction) lends its closure.
    type Transaction: RepositoriesTransaction;

    /// Runs `f` in a transaction at `level`, committing on `Ok` and rolling back on `Err`.
    ///
    /// A pool runs it as [`SqlPool::transaction`] does, again while the conflict is retryable, so
    /// effects outside the database belong before or after it. A memory database runs it once.
    ///
    /// # Errors
    ///
    /// The closure's error as it is, or a [`DatabaseError`] when beginning or committing fails.
    fn transaction<F, T, E>(
        &self,
        level: IsolationLevel,
        f: F,
    ) -> impl Future<Output = Result<T, E>>
    where
        F: AsyncFnOnce(&mut Self::Transaction) -> Result<T, E> + Clone,
        E: From<DatabaseError> + fundamental_core::Error;
}

/// A SQL model that reads and binds its columns and names its table, so a [`Repositories`] can hold it.
pub trait Stored:
    BoundTo<SqlDb>
    + SqlModel<Id: Send + Sync>
    + Model
    + ModelSchema<SqlDb>
    + FromRow
    + ToRow
    + Clone
    + Send
    + Sync
    + 'static
{
}

impl<M> Stored for M where
    M: BoundTo<SqlDb>
        + SqlModel<Id: Send + Sync>
        + Model
        + ModelSchema<SqlDb>
        + FromRow
        + ToRow
        + Clone
        + Send
        + Sync
        + 'static
{
}

impl Repositories for SqlPool {
    type Repository<M>
        = SqlRepository<M>
    where
        M: Stored;

    fn repository<M: Stored>(&self) -> SqlRepository<M> {
        Self::repository(self)
    }

    type Transaction = SqlTransaction;

    fn transaction<F, T, E>(
        &self,
        level: IsolationLevel,
        f: F,
    ) -> impl Future<Output = Result<T, E>>
    where
        F: AsyncFnOnce(&mut SqlTransaction) -> Result<T, E> + Clone,
        E: From<DatabaseError> + fundamental_core::Error,
    {
        Self::transaction(self, level, f)
    }
}
