//! Sealing a stored YSQL column in place, and unsealing one: the values a column in
//! transition (`#[model(sealing)]`, `#[model(unsealing)]`) still holds in its old form are
//! rewritten where they are.

use fundamental_core::Model;
use fundamental_core::model::{BoundTo, ENVELOPE_PATTERN, SqlDb, SqlModel, is_envelope};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{
    EncryptedString, KeyManager, RowBinding, RowParts, decode_envelope, encode_envelope,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use tracing::{info, instrument, warn};

use super::SqlRepository;
use super::reseal::{RawValue, Rewrite, key_of};
use crate::query::pg_query;
use crate::{FromRow, SqlError, SqlResult, ToRow};

/// Which way the stored values of a column in transition move.
#[derive(Clone, Copy, Debug)]
enum Direction {
    /// Plain values become envelopes.
    Sealing,
    /// Envelopes become plain values.
    Unsealing,
}

impl Direction {
    /// The columns of `M` in this transition.
    fn declared<M: Model>(self) -> &'static [&'static str] {
        match self {
            Self::Sealing => M::sealing_columns(),
            Self::Unsealing => M::unsealing_columns(),
        }
    }

    /// What a value of `column` still to move matches; `$1` is the envelope's pattern, the
    /// one the column's marker checks.
    fn pending(self, column: &str) -> String {
        match self {
            Self::Sealing => format!("({column} IS NOT NULL AND {column} !~ $1)"),
            Self::Unsealing => format!("({column} ~ $1)"),
        }
    }

    /// Whether `stored` is still to move.
    fn is_pending(self, stored: &str) -> bool {
        match self {
            Self::Sealing => !is_envelope(stored),
            Self::Unsealing => is_envelope(stored),
        }
    }
}

/// One column in transition, with the key it is sealed under.
struct Column {
    name: &'static str,
    key_id: &'static str,
}

/// The columns of `M` in the transition `direction`, with the keys that move them; `None`
/// when it has none.
fn columns<M: Model + SqlModel>(direction: Direction) -> Vec<Column> {
    direction
        .declared::<M>()
        .iter()
        .filter_map(|name| {
            let secrets = M::secret_columns().iter();
            let key_id = secrets.clone().find(|(column, _)| column == name)?.1;
            Some(Column { name, key_id })
        })
        .collect()
}

/// The key manager a conversion of `columns` needs, which counting them does not.
fn held<'k, M: SqlModel>(
    keys: Option<&'k KeyManager>,
    columns: &[Column],
) -> SqlResult<&'k KeyManager> {
    keys.ok_or_else(|| SqlError::ResealRefused {
        table: M::TABLE,
        column: columns.first().map_or("", |column| column.name),
        reason: "the repository has no key manager",
    })
}

/// What any value still to move matches.
fn pending(direction: Direction, columns: &[Column]) -> String {
    let any: Vec<String> = columns
        .iter()
        .map(|column| direction.pending(column.name))
        .collect();
    any.join(" OR ")
}

/// One batch of rows with a value still to move, in key order; the key to resume after,
/// when there is one, is bound from the parameter `resumed` numbers.
pub(super) fn scan_sql<M: SqlModel>(
    table: &str,
    pending: &str,
    resumed: Option<usize>,
    limit: usize,
) -> String {
    let key = M::KEY_COLUMNS.join(", ");
    let after = if let Some(first) = resumed {
        let bound: Vec<String> = (first..M::KEY_COLUMNS.len() + first)
            .map(|at| format!("${at}"))
            .collect();
        format!(" AND ({key}) > ({})", bound.join(", "))
    } else {
        String::new()
    };
    format!("SELECT * FROM {table} WHERE ({pending}){after} ORDER BY {key} LIMIT {limit}")
}

/// `old` in its new form for the row bound to `parts`: sealed under the column's key, or
/// opened. `None` when it has moved already, or was counted in `report` as left where it is.
fn moved<M: SqlModel>(
    direction: Direction,
    (keys, column): (&KeyManager, &Column),
    old: &str,
    parts: Option<&RowParts>,
    report: &mut ResealReport,
) -> Option<String> {
    if !direction.is_pending(old) {
        return None;
    }
    let mut refused = |why: &str| {
        warn!(
            table = M::TABLE,
            column = column.name,
            why,
            "a stored value was not moved; it is left as it is"
        );
        report.record_refused();
    };
    let Some(parts) = parts else {
        refused("the columns it is bound to could not be read");
        return None;
    };
    let binding = RowBinding::new(M::TABLE, column.name, parts);
    match direction {
        Direction::Sealing => keys
            .encrypt_string(old, column.key_id, &binding)
            .map(|sealed| encode_envelope(&sealed))
            .map_err(|_| refused("it could not be sealed under the column's key"))
            .ok(),
        Direction::Unsealing => {
            let sealed = decode_envelope::<EncryptedString>(old);
            let sealed = sealed.map_err(|_| refused("it is no envelope")).ok()?;
            keys.decrypt_string(&sealed, &binding)
                .map_err(|_| refused("it does not open for its row"))
                .ok()
        }
    }
}

/// The rows of a scan with a value that moved; the values left where they are are counted
/// in `report`.
fn rewrites<M>(
    direction: Direction,
    (keys, columns): (&KeyManager, &[Column]),
    rows: &[PgRow],
    report: &mut ResealReport,
) -> SqlResult<Vec<Rewrite>>
where
    M: SqlModel + FromRow,
{
    let mut rewrites = Vec::with_capacity(rows.len());
    for row in rows {
        let parts = M::row_bound_parts(row).ok();
        let mut changed = Vec::new();
        for column in columns {
            let Some(old) = row.try_get::<Option<String>, _>(column.name)? else {
                continue;
            };
            let new = moved::<M>(direction, (keys, column), &old, parts.as_ref(), report);
            if let Some(new) = new {
                changed.push((column.name, old, new));
            }
        }
        if !changed.is_empty() {
            rewrites.push(Rewrite {
                key: key_of::<M>(row)?,
                columns: changed,
            });
        }
    }
    Ok(rewrites)
}

impl<M> SqlRepository<M>
where
    M: BoundTo<SqlDb> + SqlModel + Model + FromRow + ToRow + Send + Sync,
{
    /// How many rows hold a plain value in a column that is being sealed in place
    /// (`#[model(sealing)]`). Zero means [`seal_stored`](Self::seal_stored) has nothing left
    /// to do, and `sealing` can be removed.
    ///
    /// One statement, answered by the engine with the pattern the column's marker checks:
    /// nothing is decrypted, so it needs no key manager. Soft-deleted rows are counted.
    ///
    /// # Errors
    ///
    /// The engine's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stored_plain(&self) -> SqlResult<u64> {
        self.pending_rows(Direction::Sealing).await
    }

    /// Seals every plain value a column being sealed in place (`#[model(sealing)]`) still
    /// holds, under the column's key and for its own row, and reports what it did.
    ///
    /// The run pages over the rows with a plain value in primary-key order,
    /// [`batch_size`](ResealOptions::with_batch_size) rows a batch, and stores each batch in
    /// a transaction of its own. It can be stopped at any batch and run again, and a run
    /// that finds nothing plain writes nothing. Soft-deleted rows are sealed too. Only the
    /// columns in transition are written, and no hook or outbox row is produced.
    ///
    /// It is safe beside the application's own writes. A row's update names the plain values
    /// it read (`WHERE key AND column = old`), so a row another statement changed first
    /// matches nothing: it is left to that write, which sealed it itself, and its values are
    /// counted as [`skipped`](ResealReport::skipped). A batch the engine refuses as a
    /// serialization conflict is run again.
    ///
    /// Code deployed before the column was `sealing` still writes plain values, and takes an
    /// envelope it reads for the value. Run this once no such code is left; what it wrote
    /// meanwhile is found by [`stored_plain`](Self::stored_plain) and by the migration that
    /// adds the column's marker, which refuses while a plain value remains.
    ///
    /// A stored plain value that itself starts as an envelope does cannot be told from one:
    /// it is left as it is, and refused when it is read. Write it again through the model.
    ///
    /// # Errors
    ///
    /// [`SqlError::ResealRefused`] when `M` has such a column and the repository no key
    /// manager; otherwise the engine's error. The batches committed before an error stay
    /// committed.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn seal_stored(&self, options: &ResealOptions) -> SqlResult<ResealReport> {
        self.move_stored(Direction::Sealing, options).await
    }

    /// How many rows hold an envelope in a column that is being unsealed in place
    /// (`#[model(unsealing)]`). Zero means [`open_stored`](Self::open_stored) has nothing
    /// left to do, and `unsealing` can be removed. It needs no key manager.
    ///
    /// # Errors
    ///
    /// The engine's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stored_sealed(&self) -> SqlResult<u64> {
        self.pending_rows(Direction::Unsealing).await
    }

    /// Opens every envelope a column being unsealed in place (`#[model(unsealing)]`) still
    /// holds and stores the plain value in its place, as [`seal_stored`](Self::seal_stored)
    /// seals: in batches, resumable, and beside the application's own writes.
    ///
    /// An envelope under a key the manager does not hold, or that does not open for its
    /// row, is counted as [`failed`](ResealReport::failed) and left as it is; the migration
    /// that ends the transition refuses while one remains.
    ///
    /// # Errors
    ///
    /// As [`seal_stored`](Self::seal_stored).
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn open_stored(&self, options: &ResealOptions) -> SqlResult<ResealReport> {
        self.move_stored(Direction::Unsealing, options).await
    }

    /// How many rows hold a value still to move in `direction`.
    async fn pending_rows(&self, direction: Direction) -> SqlResult<u64> {
        let columns = columns::<M>(direction);
        if columns.is_empty() {
            return Ok(0);
        }
        self.timed("in_place_pending", async {
            let table = self.schema.qualify(M::TABLE);
            let predicate = pending(direction, &columns);
            let count = format!("SELECT COUNT(*) FROM {table} WHERE {predicate}");
            let pending = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count))
                .bind(ENVELOPE_PATTERN)
                .fetch_one(&mut *self.connector.acquire().await?)
                .await?;
            Ok(u64::try_from(pending).unwrap_or_default())
        })
        .await
    }

    /// Moves every value still to move in `direction`, a batch at a time.
    async fn move_stored(
        &self,
        direction: Direction,
        options: &ResealOptions,
    ) -> SqlResult<ResealReport> {
        let mut report = ResealReport::new();
        let columns = columns::<M>(direction);
        if columns.is_empty() {
            report.mark_complete();
            return Ok(report);
        }
        let keys = held::<M>(self.key_manager.as_deref(), &columns)?;
        let pending = pending(direction, &columns);
        let mut after = None;
        while options.allows_another_batch(report.batches()) {
            let scan = self.pending_batch(&pending, after.as_deref(), options.batch_size());
            let rows = self.timed("in_place_scan", scan).await?;
            let Some(last) = rows.last() else {
                report.mark_complete();
                break;
            };
            after = Some(key_of::<M>(last)?);
            let rewrites = rewrites::<M>(direction, (keys, &columns), &rows, &mut report)?;
            let read: usize = rewrites.iter().map(|row| row.columns.len()).sum();
            let read = u64::try_from(read).unwrap_or(u64::MAX);
            let rewritten = self.timed("in_place", self.rewrite(&rewrites)).await?;
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                ?direction,
                batch = report.batches(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                "moved a batch of stored values in place"
            );
            if rows.len() < options.batch_size() {
                report.mark_complete();
                break;
            }
        }
        Ok(report)
    }

    /// One batch of rows with a value still to move, after the key `after`.
    async fn pending_batch(
        &self,
        pending: &str,
        after: Option<&[RawValue]>,
        limit: usize,
    ) -> SqlResult<Vec<PgRow>> {
        let table = self.schema.qualify(M::TABLE);
        let scan = scan_sql::<M>(&table, pending, after.map(|_| 2), limit);
        let mut query = pg_query(scan).bind(ENVELOPE_PATTERN);
        for value in after.into_iter().flatten() {
            query = query.bind(value.clone());
        }
        Ok(query
            .fetch_all(&mut *self.connector.acquire().await?)
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Model;
    use fundamental_core::model::{BoundTo, SqlDb, SqlModel};

    use super::{Column, Direction, pending, scan_sql};

    struct Account;
    impl Model for Account {
        const TYPE_NAME: &'static str = "Account";
    }
    impl BoundTo<SqlDb> for Account {}
    impl SqlModel for Account {
        type Id = ();
        fn id(&self) -> &Self::Id {
            &()
        }
        const TABLE: &'static str = "accounts";
        const KEY_COLUMNS: &'static [&'static str] = &["tenant", "id"];
    }

    fn columns() -> [Column; 2] {
        let column = |name| Column {
            name,
            key_id: "pii",
        };
        [column("token"), column("note")]
    }

    #[test]
    fn a_value_still_to_seal_is_one_the_marker_would_refuse() {
        assert_eq!(
            pending(Direction::Sealing, &columns()),
            "(token IS NOT NULL AND token !~ $1) OR (note IS NOT NULL AND note !~ $1)"
        );
        assert_eq!(
            pending(Direction::Unsealing, &columns()),
            "(token ~ $1) OR (note ~ $1)"
        );
    }

    #[test]
    fn a_scan_pages_over_the_pending_rows_in_key_order() {
        let pending = pending(Direction::Sealing, &columns()[..1]);
        assert_eq!(
            scan_sql::<Account>("app.accounts", &pending, None, 500),
            "SELECT * FROM app.accounts WHERE ((token IS NOT NULL AND token !~ $1)) \
             ORDER BY tenant, id LIMIT 500"
        );
        assert_eq!(
            scan_sql::<Account>("app.accounts", &pending, Some(2), 500),
            "SELECT * FROM app.accounts WHERE ((token IS NOT NULL AND token !~ $1)) \
             AND (tenant, id) > ($2, $3) ORDER BY tenant, id LIMIT 500"
        );
    }
}
