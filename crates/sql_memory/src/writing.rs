use fundamental_db::{DatabaseError, DatabaseResult, FilterValue};
use fundamental_sql::sqlx::{Encode, Postgres, Type};

use crate::Held;
use crate::cells::{cell_of, column};
use crate::compare::same;
use crate::memory_database::Row;
use crate::reading::{key, same_key};
use crate::unique::{Unique, refuse_clash, unique_indexes};

/// What a write of one model's rows is held to: where its key stands and its `unique` indexes.
///
/// The same checks run on a repository's rows and on a transaction's, so a write is refused
/// alike in both.
pub(crate) struct Shape {
    key: Vec<usize>,
    unique: Vec<Unique>,
}

impl Shape {
    /// `M`'s key and `unique` indexes.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Configuration`] for an index whose condition cannot be read.
    pub(crate) fn of<M: Held>() -> DatabaseResult<Self> {
        Ok(Self {
            key: key::<M>()?,
            unique: unique_indexes::<M>()?,
        })
    }

    /// Whether two rows' cells hold one key.
    pub(crate) fn same_key(&self, left: &[FilterValue], right: &[FilterValue]) -> bool {
        same_key(&self.key, left, right)
    }

    /// Where the row holding `cells`' key stands among `rows`.
    pub(crate) fn at<M>(&self, rows: &[Row<M>], cells: &[FilterValue]) -> Option<usize> {
        rows.iter()
            .position(|held| self.same_key(&held.cells, cells))
    }

    /// Adds `row`, refused when its key is held or it clashes on a `unique` index.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ConstraintViolation`] naming the primary key or the index.
    pub(crate) fn insert<M: Held>(
        &self,
        rows: &mut Vec<Row<M>>,
        row: Row<M>,
    ) -> DatabaseResult<()> {
        if self.at(rows, &row.cells).is_some() {
            return Err(DatabaseError::unique_violation(format!(
                "{}_pkey",
                M::TABLE
            )));
        }
        self.refuse_clash::<M>(rows, &row.cells, None)?;
        rows.push(row);
        Ok(())
    }

    /// Adds `row` unless its key is held: whether it was added.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ConstraintViolation`] when it clashes on a `unique` index.
    pub(crate) fn insert_if_absent<M: Held>(
        &self,
        rows: &mut Vec<Row<M>>,
        row: Row<M>,
    ) -> DatabaseResult<bool> {
        if self.at(rows, &row.cells).is_some() {
            return Ok(false);
        }
        self.insert(rows, row)?;
        Ok(true)
    }

    /// Replaces the row `row`'s key names.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::NotFound`] when no row holds the key, or a `unique` clash.
    pub(crate) fn update<M: Held>(&self, rows: &mut [Row<M>], row: Row<M>) -> DatabaseResult<()> {
        let at = self
            .at(rows, &row.cells)
            .ok_or_else(|| DatabaseError::not_found(M::TYPE_NAME, "<key>"))?;
        self.replace(rows, at, row)
    }

    /// Replaces the row `row`'s key names, or adds it when none does.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ConstraintViolation`] when it clashes on a `unique` index.
    pub(crate) fn upsert<M: Held>(
        &self,
        rows: &mut Vec<Row<M>>,
        row: Row<M>,
    ) -> DatabaseResult<()> {
        match self.at(rows, &row.cells) {
            Some(at) => self.replace(rows, at, row),
            None => self.insert(rows, row),
        }
    }

    /// Puts `row` at `at`, still deleted as it was, unless it clashes on a `unique` index.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ConstraintViolation`] naming the index it clashes on.
    pub(crate) fn replace<M: Held>(
        &self,
        rows: &mut [Row<M>],
        at: usize,
        row: Row<M>,
    ) -> DatabaseResult<()> {
        let Some(held) = rows.get(at) else {
            return Ok(());
        };
        let row = held.replaced(row);
        self.refuse_clash::<M>(rows, &row.cells, Some(at))?;
        if let Some(held) = rows.get_mut(at) {
            *held = row;
        }
        Ok(())
    }

    /// Refuses `cells` as a second row of a `unique` index among `rows`, the one at `except` aside.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::ConstraintViolation`] naming the index it clashes on.
    pub(crate) fn refuse_clash<M: Held>(
        &self,
        rows: &[Row<M>],
        cells: &[FilterValue],
        except: Option<usize>,
    ) -> DatabaseResult<()> {
        refuse_clash::<M>(&self.unique, cells, others(rows, except))
    }
}

/// The row a single-column key names.
pub(crate) struct ById {
    column: usize,
    id: FilterValue,
}

impl ById {
    /// The row of `M` whose key is `id`.
    ///
    /// # Errors
    ///
    /// [`DatabaseError::Configuration`] when `id` cannot be bound.
    pub(crate) fn of<M: Held, Id>(id: &Id) -> DatabaseResult<Self>
    where
        Id: for<'q> Encode<'q, Postgres> + Type<Postgres>,
    {
        Ok(Self {
            id: cell_of(id)?,
            column: column::<M>(M::PRIMARY_KEY)?,
        })
    }

    /// Where the row stands among `rows`, deleted softly or not.
    pub(crate) fn at<M>(&self, rows: &[Row<M>]) -> Option<usize> {
        rows.iter().position(|row| {
            row.cells
                .get(self.column)
                .is_some_and(|cell| same(cell, &self.id))
        })
    }
}

fn others<M>(
    rows: &[Row<M>],
    except: Option<usize>,
) -> impl Iterator<Item = &[FilterValue]> + Clone {
    rows.iter()
        .enumerate()
        .filter(move |(at, _)| Some(*at) != except)
        .map(|(_, row)| row.cells.as_slice())
}
