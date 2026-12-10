use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt::{self, Debug, Formatter};

use fundamental_core::model::SqlDb;
use fundamental_db::{
    DatabaseError, DatabaseResult, FilterValue, KeyedRepositoryTransaction, RepositoryTransaction,
    Transaction, TransactionScope,
};
use fundamental_sql::sqlx::{Encode, Postgres, Type};
use tokio::sync::OwnedMutexGuard;
use tracing::{debug, error, instrument};

use crate::memory_database::Row;
use crate::writing::{ById, Shape};
use crate::{Held, MemoryDatabase};

/// A transaction over a [`MemoryDatabase`]: its writes are seen inside it and published together
/// by its commit.
///
/// Begun with [`Transactional::begin`](fundamental_db::Transactional::begin), and written through
/// the same [`RepositoryTransaction`] and [`KeyedRepositoryTransaction`] a SQL transaction is.
///
/// - **Serial.** One transaction runs at a time: a second one begun meanwhile waits until the
///   first ends. Every isolation level is accepted, since a serial run satisfies each. Retries
///   and lock waits are not simulated.
/// - **Visibility.** A read inside it sees its own writes. Nothing it writes is seen outside it
///   until its commit, which publishes every write at once. A rollback, or dropping it
///   uncommitted, discards every write.
/// - **Writes outside it.** A repository may write while it is open. Its commit lays its own
///   writes over the rows committed by then, so a row written outside it is kept. When a row it
///   wrote was also written outside it meanwhile (inserted, changed or deleted), or one of its
///   rows clashes on a `unique` index with a row written outside it, the commit fails and
///   publishes nothing, so no write is lost.
/// - **Refused.** Savepoints are refused with [`DatabaseError::Transaction`], never ignored. A
///   read-only transaction refuses every write with the same error.
pub struct MemoryTransaction {
    database: MemoryDatabase,
    /// Each model's rows as this transaction sees them, copied from the committed ones on first use.
    staged: HashMap<TypeId, Box<dyn Stage>>,
    read_only: bool,
    ended: bool,
    /// Held until the transaction is dropped, so the next one waits.
    _turn: OwnedMutexGuard<()>,
}

impl MemoryTransaction {
    pub(crate) fn new(
        database: MemoryDatabase,
        turn: OwnedMutexGuard<()>,
        read_only: bool,
    ) -> Self {
        Self {
            database,
            staged: HashMap::new(),
            read_only,
            ended: false,
            _turn: turn,
        }
    }

    /// Marks the transaction committed or rolled back, so dropping it says nothing more.
    const fn end(&mut self) {
        self.ended = true;
    }

    /// Runs `work` over `M`'s rows as this transaction sees them.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Internal`] when the rows staged for `M` are held as another model's.
    fn with_rows<M: Held, R>(
        &mut self,
        work: impl FnOnce(&mut Staged<M>) -> R,
    ) -> DatabaseResult<R> {
        let database = &self.database;
        let stage = self.staged.entry(TypeId::of::<M>()).or_insert_with(|| {
            let seen = database.with_rows(|rows: &mut Vec<Row<M>>| rows.clone());
            Box::new(Staged::<M> {
                rows: seen.clone(),
                seen,
                written: Vec::new(),
            })
        });
        let Some(staged) = stage.as_any_mut().downcast_mut::<Staged<M>>() else {
            error!(
                model = M::TYPE_NAME,
                "a memory transaction's staged rows are held as another model's"
            );
            return Err(misheld::<M>());
        };
        Ok(work(staged))
    }

    /// Runs the write `work` over `M`'s rows, refused in a read-only transaction.
    fn write<M: Held, R>(
        &mut self,
        work: impl FnOnce(&mut Staged<M>) -> DatabaseResult<R>,
    ) -> DatabaseResult<R> {
        if self.read_only {
            return Err(DatabaseError::transaction(
                format!(
                    "a read-only memory transaction writes no `{}` rows",
                    M::TYPE_NAME
                ),
                false,
            ));
        }
        self.with_rows(work)?
    }

    /// Writes `model`'s row through `put`, and returns the model as stored.
    fn written<M: Held>(
        &mut self,
        model: &M,
        put: impl FnOnce(&Shape, &mut Vec<Row<M>>, Row<M>) -> DatabaseResult<()>,
    ) -> DatabaseResult<M> {
        let row = Row::of(model)?;
        let stored = row.model.clone();
        let shape = Shape::of::<M>()?;
        self.write(|staged: &mut Staged<M>| {
            let cells = row.cells.clone();
            put(&shape, &mut staged.rows, row)?;
            staged.written.push(cells);
            Ok(())
        })?;
        Ok(stored)
    }
}

impl Transaction<SqlDb> for MemoryTransaction {
    /// Publishes every write at once over the rows committed by now.
    ///
    /// # Errors
    ///
    /// Nothing is published when it fails:
    ///
    /// - [`DatabaseError::Transaction`], marked rolled back, when a row it wrote was also written
    ///   outside it meanwhile; it may be run again.
    /// - [`DatabaseError::ConstraintViolation`] when a write clashes on a `unique` index with a
    ///   row written outside the transaction meanwhile.
    #[instrument(level = "debug", skip_all, fields(tables = self.staged.len()), err(Debug))]
    async fn commit(mut self) -> DatabaseResult<()> {
        self.end();
        let staged = &self.staged;
        self.database.with_tables(|tables| {
            let published = staged
                .iter()
                .map(|(model, stage)| {
                    let committed = tables.get(model).map(|table| &**table);
                    Ok((*model, stage.published(committed)?))
                })
                .collect::<DatabaseResult<Vec<_>>>()?;
            tables.extend(published);
            Ok::<_, DatabaseError>(())
        })?;
        debug!("memory transaction committed");
        Ok(())
    }

    #[instrument(level = "debug", skip_all, fields(tables = self.staged.len()))]
    async fn rollback(mut self) -> DatabaseResult<()> {
        self.end();
        debug!("memory transaction rolled back: its writes are discarded");
        Ok(())
    }
}

impl TransactionScope<SqlDb> for MemoryTransaction {
    /// Refused: a memory transaction commits or rolls back whole.
    #[instrument(level = "debug", skip(self), err(Debug))]
    async fn savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }

    /// Refused: a memory transaction commits or rolls back whole.
    #[instrument(level = "debug", skip(self), err(Debug))]
    async fn rollback_to_savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }

    /// Refused: a memory transaction commits or rolls back whole.
    #[instrument(level = "debug", skip(self), err(Debug))]
    async fn release_savepoint(&mut self, name: &str) -> DatabaseResult<()> {
        Err(no_savepoints(name))
    }
}

impl<M: Held> RepositoryTransaction<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync,
{
    type Id = M::Id;

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn insert(&mut self, model: &M) -> DatabaseResult<M> {
        self.written(model, |shape, rows, row| shape.insert(rows, row))
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn update(&mut self, model: &M) -> DatabaseResult<M> {
        self.written(model, |shape, rows, row| shape.update(rows, row))
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn upsert(&mut self, model: &M) -> DatabaseResult<M> {
        self.written(model, |shape, rows, row| shape.upsert(rows, row))
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn insert_if_absent(&mut self, model: &M) -> DatabaseResult<Option<M>> {
        let mut inserted = false;
        let stored = self.written(model, |shape, rows, row| {
            inserted = shape.insert_if_absent(rows, row)?;
            Ok(())
        })?;
        Ok(inserted.then_some(stored))
    }
}

impl<M: Held> KeyedRepositoryTransaction<M, SqlDb> for MemoryTransaction
where
    M::Id: Send + Sync + for<'q> Encode<'q, Postgres> + Type<Postgres>,
{
    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn find(&mut self, id: &M::Id) -> DatabaseResult<Option<M>> {
        let id = ById::of::<M, _>(id)?;
        self.with_rows(|staged: &mut Staged<M>| {
            id.at(&staged.rows)
                .and_then(|at| staged.rows.get(at))
                .filter(|row| !row.deleted())
                .map(|row| row.model.clone())
        })
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE))]
    async fn find_required(&mut self, id: &M::Id) -> DatabaseResult<M> {
        KeyedRepositoryTransaction::<M, SqlDb>::find(self, id)
            .await?
            .ok_or_else(|| DatabaseError::not_found(M::TYPE_NAME, "<id>"))
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn exists(&mut self, id: &M::Id) -> DatabaseResult<bool> {
        Ok(KeyedRepositoryTransaction::<M, SqlDb>::find(self, id)
            .await?
            .is_some())
    }

    #[instrument(level = "debug", skip_all, fields(table = M::TABLE), err(Debug))]
    async fn delete(&mut self, id: &M::Id) -> DatabaseResult<bool> {
        let id = ById::of::<M, _>(id)?;
        self.write(|staged: &mut Staged<M>| {
            let Some(at) = id.at(&staged.rows) else {
                return Ok(false);
            };
            let gone = staged.rows.remove(at);
            staged.written.push(gone.cells);
            Ok(true)
        })
    }
}

impl Drop for MemoryTransaction {
    fn drop(&mut self) {
        if !self.ended {
            debug!(
                tables = self.staged.len(),
                "memory transaction dropped uncommitted: its writes are discarded"
            );
        }
    }
}

impl Debug for MemoryTransaction {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTransaction")
            .field("tables", &self.staged.len())
            .field("read_only", &self.read_only)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

/// One model's rows as a transaction sees them, and the rows it wrote, by their cells.
struct Staged<M> {
    rows: Vec<Row<M>>,
    /// The committed rows as they stood when the transaction first read or wrote the model.
    seen: Vec<Row<M>>,
    /// The cells of each row the transaction inserted, replaced or deleted; only their key is read.
    written: Vec<Vec<FilterValue>>,
}

/// A model's staged rows, whatever the model.
trait Stage: Send + Sync {
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// The `committed` table with each row this transaction wrote laid over it.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Transaction`] when a row it wrote was also written outside it,
    /// [`DatabaseError::ConstraintViolation`] when a written row clashes on a `unique` index with
    /// a row committed outside the transaction, and [`DatabaseError::Internal`] when `committed`
    /// holds another model's rows.
    fn published(
        &self,
        committed: Option<&(dyn Any + Send)>,
    ) -> DatabaseResult<Box<dyn Any + Send>>;
}

impl<M: Held> Stage for Staged<M> {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn published(
        &self,
        committed: Option<&(dyn Any + Send)>,
    ) -> DatabaseResult<Box<dyn Any + Send>> {
        let shape = Shape::of::<M>()?;
        let mut rows = match committed {
            // No row of the model was ever read or written outside the transaction.
            None => Vec::new(),
            Some(table) => {
                let Some(rows) = table.downcast_ref::<Vec<Row<M>>>() else {
                    error!(
                        model = M::TYPE_NAME,
                        "a memory database's committed rows are held as another model's"
                    );
                    return Err(misheld::<M>());
                };
                rows.clone()
            }
        };
        for cells in &self.written {
            self.refuse_written_outside(&shape, &rows, cells)?;
        }
        for cells in &self.written {
            rows.retain(|held| !shape.same_key(&held.cells, cells));
            let ours = shape.at(&self.rows, cells).and_then(|at| self.rows.get(at));
            if let Some(row) = ours {
                rows.push(row.clone());
            }
        }
        for cells in &self.written {
            let ours = shape.at(&rows, cells);
            if let Some((at, row)) = ours.and_then(|at| Some((at, rows.get(at)?))) {
                shape.refuse_clash::<M>(&rows, &row.cells, Some(at))?;
            }
        }
        Ok(Box::new(rows))
    }
}

impl<M: Held> Staged<M> {
    /// Refuses the row holding `cells`' key when it was written outside the transaction: its
    /// `committed` version is no longer the one the transaction saw.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Transaction`], marked rolled back, so the transaction may be run again.
    fn refuse_written_outside(
        &self,
        shape: &Shape,
        committed: &[Row<M>],
        cells: &[FilterValue],
    ) -> DatabaseResult<()> {
        let version = |rows: &[Row<M>]| {
            shape
                .at(rows, cells)
                .and_then(|at| rows.get(at))
                .map(|row| row.version)
        };
        if version(&self.seen) == version(committed) {
            return Ok(());
        }
        Err(DatabaseError::transaction(
            format!(
                "a `{}` row this memory transaction wrote was written outside it while it was \
                 open: nothing of the transaction is published, and it may be run again",
                M::TYPE_NAME
            ),
            true,
        ))
    }
}

/// The error for `M`'s rows held under another model's type.
fn misheld<M: Held>() -> DatabaseError {
    DatabaseError::internal(format!(
        "the memory database's `{}` rows are held as another model's",
        M::TYPE_NAME
    ))
}

fn no_savepoints(name: &str) -> DatabaseError {
    DatabaseError::transaction(
        format!(
            "the memory database runs no savepoint (`{name}`): a memory transaction commits or \
             rolls back whole"
        ),
        false,
    )
}
