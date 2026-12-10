use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fundamental_core::model::SqlDb;
use fundamental_db::{DatabaseResult, FilterValue, TransactionOptions, Transactional};
use parking_lot::Mutex;
use tracing::{debug, instrument};

use chrono::{DateTime, Utc};

use crate::cells::cells_of;
use crate::{Held, MemoryRepository, MemoryTransaction};

/// Every model's rows, held in memory and shared by each clone.
///
/// A [`MemoryTransaction`] is begun on it through [`Transactional<SqlDb>`], as on a pool.
#[derive(Clone, Default)]
pub struct MemoryDatabase {
    tables: Arc<Mutex<Tables>>,
    /// Held by the one open transaction; a second one begun waits for it.
    turn: Arc<tokio::sync::Mutex<()>>,
}

/// Each model's rows, a `Vec<Row<M>>` keyed by `M`'s type.
pub(crate) type Tables = HashMap<TypeId, Box<dyn Any + Send>>;

/// A row as held: the model, its cells in column order, then when it was deleted for a soft-deleted model.
#[derive(Clone)]
pub(crate) struct Row<M> {
    pub(crate) model: M,
    pub(crate) cells: Vec<FilterValue>,
    /// Which write made the row as it is: a new one is taken at every write, so a commit tells a
    /// row written outside its transaction from the one the transaction saw.
    pub(crate) version: u64,
}

/// The next row version; versions are unique across every database of the process.
fn next_version() -> u64 {
    static VERSIONS: AtomicU64 = AtomicU64::new(0);
    VERSIONS.fetch_add(1, Ordering::Relaxed)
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
        Ok(Self {
            model,
            cells,
            version: next_version(),
        })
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
        self.version = next_version();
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

    /// Runs `work` over every table at once, as a commit publishes a transaction's writes.
    pub(crate) fn with_tables<R>(&self, work: impl FnOnce(&mut Tables) -> R) -> R {
        work(&mut self.tables.lock())
    }
}

impl Transactional<SqlDb> for MemoryDatabase {
    type Transaction = MemoryTransaction;

    /// Begins a transaction once the open one, if any, has ended.
    ///
    /// Every isolation level is accepted: one transaction at a time satisfies each.
    #[instrument(
        level = "debug",
        skip_all,
        fields(isolation = ?options.isolation_level, read_only = options.read_only)
    )]
    async fn begin_with(&self, options: TransactionOptions) -> DatabaseResult<MemoryTransaction> {
        let turn = Arc::clone(&self.turn).lock_owned().await;
        debug!("memory transaction begun");
        Ok(MemoryTransaction::new(
            self.clone(),
            turn,
            options.read_only,
        ))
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
}
