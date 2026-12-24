use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use fundamental_core::Error;
use fundamental_core::model::SqlDb;
use fundamental_db::{
    DatabaseError, DatabaseResult, FilterValue, IsolationLevel, TransactionOptions, Transactional,
    finalize_observed,
};
use fundamental_sql::SqlError;
use parking_lot::Mutex;
use tracing::{debug, instrument, warn};

use chrono::{DateTime, Utc};

use crate::cells::cells_of;
use crate::compare::same;
use crate::memory_ledger::MemoryLedger;
use crate::{Held, MemoryRepository, MemoryTransaction};

/// Every model's rows, held in memory and shared by each clone.
///
/// [`begin`](Transactional::begin) opens a [`MemoryTransaction`] on it.
#[derive(Clone, Default)]
pub struct MemoryDatabase {
    tables: Arc<Mutex<HashMap<TypeId, Box<dyn Any + Send>>>>,
    ledger: Arc<Mutex<MemoryLedger>>,
}

/// A row as held: the model, its cells in column order, then when it was deleted for a soft-deleted model.
#[derive(Clone)]
pub(crate) struct Row<M> {
    pub(crate) model: M,
    pub(crate) cells: Vec<FilterValue>,
}

impl<M: Held> Row<M> {
    /// The row `model` is written as, not deleted.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Configuration`](fundamental_db::DatabaseError) when a value cannot be bound.
    pub(crate) fn of(model: &M) -> DatabaseResult<Self> {
        let model = model.clone().into_stored();
        let mut cells = cells_of(&model)?;
        if M::SOFT_DELETE {
            cells.push(FilterValue::Null);
        }
        Ok(Self { model, cells })
    }

    pub(crate) fn deleted(&self) -> bool {
        M::SOFT_DELETE
            && self
                .cells
                .get(M::columns().len())
                .is_some_and(|cell| !matches!(cell, FilterValue::Null))
    }

    /// Marks the row deleted softly at `at`, or not deleted for `None`.
    pub(crate) fn delete_softly(&mut self, at: Option<DateTime<Utc>>) {
        if let Some(cell) = self.cells.get_mut(M::columns().len()) {
            *cell = at.map_or(FilterValue::Null, FilterValue::TimestampTz);
        }
    }

    /// The row holding `replacement`'s model, still deleted as this one was.
    pub(crate) fn replaced(&self, replacement: Self) -> Self {
        let mut row = replacement;
        let at = M::columns().len();
        if let (Some(kept), Some(cell)) = (self.cells.get(at), row.cells.get_mut(at)) {
            cell.clone_from(kept);
        }
        row
    }
}

impl MemoryDatabase {
    /// A database that holds no rows.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `migrations` (`(name, sql)` pairs) as applied, in order, and returns the names
    /// this call applied: each one once, so a second call with the same list applies nothing.
    ///
    /// No SQL runs and no guard judges it: only the tables a statement creates, drops or
    /// renames are followed, and the repositories hold rows with or without a migration. An
    /// app applies its migration list through `MigrateRunner::apply_memory`, which judges it
    /// first.
    ///
    /// # Errors
    ///
    /// [`SqlError::MigrationChanged`] when an applied migration's text differs now; nothing
    /// is applied then.
    #[expect(
        clippy::cognitive_complexity,
        reason = "one call; the span's error event expansion is counted"
    )]
    #[instrument(skip_all, fields(candidates = migrations.len()), err(Debug))]
    pub fn apply_migrations(&self, migrations: &[(&str, &str)]) -> Result<Vec<String>, SqlError> {
        self.ledger.lock().apply(migrations)
    }

    /// The names of the applied migrations, in the order applied.
    #[must_use]
    pub fn applied_migrations(&self) -> Vec<String> {
        self.ledger.lock().applied()
    }

    /// The names of the tables the applied migrations leave, sorted and unqualified.
    #[must_use]
    pub fn tables(&self) -> Vec<String> {
        self.ledger.lock().tables()
    }

    /// The repository of `M`'s rows.
    #[must_use]
    pub fn repository<M>(&self) -> MemoryRepository<M> {
        MemoryRepository::new(self.clone())
    }

    /// Runs `work` over `M`'s rows, one writer or reader at a time.
    pub(crate) fn with_rows<M: Send + 'static, R>(
        &self,
        work: impl FnOnce(&mut Vec<Row<M>>) -> R,
    ) -> R {
        let mut tables = self.tables.lock();
        let table = tables
            .entry(TypeId::of::<M>())
            .or_insert_with(|| Box::new(Vec::<Row<M>>::new()));
        match table.downcast_mut::<Vec<Row<M>>>() {
            Some(rows) => work(rows),
            // Each table is keyed by its own model's type, so the downcast always holds.
            None => work(&mut Vec::new()),
        }
    }

    /// A copy of `M`'s rows as they are now.
    pub(crate) fn rows<M: Clone + Send + 'static>(&self) -> Vec<Row<M>> {
        self.with_rows(|rows: &mut Vec<Row<M>>| rows.clone())
    }

    /// Writes every table of `staged` over this database's own, in one step, unless a table
    /// `read` holds changed here since it was read.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Transaction`], retryable, naming the first table another writer changed;
    /// nothing is written then.
    pub(crate) fn commit(
        &self,
        staged: &Self,
        read: &HashMap<TypeId, Box<dyn Snapshot>>,
    ) -> DatabaseResult<()> {
        let mut tables = self.tables.lock();
        if let Some(changed) = read
            .iter()
            .find(|(model, snapshot)| !snapshot.unchanged(tables.get(model).map(Box::as_ref)))
            .map(|(_, snapshot)| snapshot.table())
        {
            return Err(DatabaseError::transaction(
                format!(
                    "could not serialize access: `{changed}` was written outside the transaction \
                     after the transaction read it"
                ),
                true,
            ));
        }
        for (model, table) in staged.tables.lock().drain() {
            tables.insert(model, table);
        }
        Ok(())
    }
}

/// A table as a transaction first read it, to tell at commit whether another writer changed it.
pub(crate) trait Snapshot: Send + Sync {
    /// The table's name, for the error that refuses a commit.
    fn table(&self) -> &'static str;

    /// Whether `table`, the shared table now, still holds the rows this snapshot read.
    fn unchanged(&self, table: Option<&(dyn Any + Send)>) -> bool;
}

impl<M: Held> Snapshot for Vec<Row<M>> {
    fn table(&self) -> &'static str {
        M::TABLE
    }

    fn unchanged(&self, table: Option<&(dyn Any + Send)>) -> bool {
        let now = table
            .and_then(|table| table.downcast_ref::<Self>())
            .map_or(&[][..], Vec::as_slice);
        self.len() == now.len()
            && self.iter().zip(now).all(|(read, held)| {
                read.cells.len() == held.cells.len()
                    && read.cells.iter().zip(&held.cells).all(|(a, b)| {
                        matches!((a, b), (FilterValue::Null, FilterValue::Null)) || same(a, b)
                    })
            })
    }
}

impl Transactional<SqlDb> for MemoryDatabase {
    type Transaction = MemoryTransaction;
    type Isolation = IsolationLevel;

    /// Opens a transaction on this database's rows; every level is kept as `SERIALIZABLE`.
    async fn begin_with(&self, options: TransactionOptions) -> DatabaseResult<MemoryTransaction> {
        Ok(MemoryTransaction::new(self.clone(), options.read_only))
    }
}

impl std::fmt::Debug for MemoryDatabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryDatabase")
            .field("tables", &self.tables.lock().len())
            .finish()
    }
}

impl fundamental_sql::Repositories for MemoryDatabase {
    type Repository<M>
        = MemoryRepository<M>
    where
        M: fundamental_sql::Stored;

    fn repository<M: fundamental_sql::Stored>(&self) -> MemoryRepository<M> {
        Self::repository(self)
    }

    type Transaction = MemoryTransaction;

    #[instrument(level = "debug", skip(self, f), fields(op = "transaction", isolation = %level.as_sql()))]
    async fn transaction<F, T, E>(&self, level: IsolationLevel, f: F) -> Result<T, E>
    where
        F: AsyncFnOnce(&mut MemoryTransaction) -> Result<T, E> + Clone,
        E: From<DatabaseError> + Error,
    {
        let mut tx = self.begin(level).await?;
        let outcome = f(&mut tx).await.inspect_err(|error| {
            debug!(code = error.error_code(), "closure failed; rolling back");
        });
        finalize_observed(tx, outcome, |error| {
            warn!(code = error.error_code(), %error, "commit refused");
            error
        })
        .await
    }
}
