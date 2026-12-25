//! Resealing a YSQL model's `Secret` columns under the keys they name today.

use fundamental_core::model::{BoundTo, SqlDb, SqlModel};
use fundamental_core::{Error as _, Model};
use fundamental_db::{DatabaseResult, RepositoryReseal, ResealOptions, ResealReport};
use fundamental_encryption::{KeyManager, RowBinding, RowParts, SealState};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgRow, PgTypeInfo, PgValueFormat, Postgres};
use sqlx::{Connection, Encode, Row, Type, ValueRef};
use tracing::{info, instrument, warn};

use super::SqlRepository;
use crate::query::pg_query;
use crate::{FromRow, SqlError, SqlResult, ToRow};

/// How many times one batch's write transaction is run when the engine asks for it again.
const WRITE_ATTEMPTS: u32 = 3;

/// One `Secret` column, ready to be asked for.
struct Column {
    name: &'static str,
    /// The id of the key the column is sealed under today.
    key_id: &'static str,
    /// What every envelope under that key, at its current version, contains.
    marker: String,
}

/// One key column's value as the server sent it, bound back exactly as it came: a reseal
/// addresses and orders rows by their key without knowing the key's Rust type.
#[derive(Clone)]
pub(super) struct RawValue {
    type_info: PgTypeInfo,
    bytes: Vec<u8>,
}

impl RawValue {
    /// The value `row` holds under the key column `column`.
    fn read(row: &PgRow, column: &'static str) -> SqlResult<Self> {
        let value = row.try_get_raw(column)?;
        let bytes = match (value.format(), value.as_bytes()) {
            (PgValueFormat::Binary, Ok(bytes)) => bytes.to_vec(),
            _ => {
                return Err(SqlError::RowConversion(format!(
                    "key column {column} is null or was not read in the binary format"
                )));
            }
        };
        Ok(Self {
            type_info: value.type_info().into_owned(),
            bytes,
        })
    }
}

impl Type<Postgres> for RawValue {
    /// Never what is sent: [`Encode::produces`] names the type the value was read as.
    fn type_info() -> PgTypeInfo {
        <str as Type<Postgres>>::type_info()
    }

    fn compatible(_: &PgTypeInfo) -> bool {
        true
    }
}

impl Encode<'_, Postgres> for RawValue {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        buf.extend_from_slice(&self.bytes);
        Ok(IsNull::No)
    }

    fn produces(&self) -> Option<PgTypeInfo> {
        Some(self.type_info.clone())
    }
}

/// One row with stale values that opened: its key, and each column's old and new envelope.
pub(super) struct Rewrite {
    pub(super) key: Vec<RawValue>,
    pub(super) columns: Vec<(&'static str, String, String)>,
}

/// The `Secret` columns of `M` with the keys of `keys`, or `None` for a model with none.
fn secret_columns<M: Model + SqlModel>(
    keys: Option<&KeyManager>,
) -> SqlResult<Option<(&KeyManager, Vec<Column>)>> {
    let Some((first, _)) = M::secret_columns().first() else {
        return Ok(None);
    };
    // While its rows are rebound they are sealed to two sets of columns, and `rebind`
    // seals each under its key's current version as it goes.
    if M::rebinding().is_some() {
        return Ok(None);
    }
    let refused = |column, reason| SqlError::ResealRefused {
        table: M::TABLE,
        column,
        reason,
    };
    let keys = keys.ok_or_else(|| refused(*first, "the repository has no key manager"))?;
    // A column in transition holds plain values too, and is converted by its own run.
    let columns = M::secret_columns()
        .iter()
        .filter(|(name, _)| !M::unsealing_columns().contains(name))
        .filter(|(name, _)| !M::sealing_columns().contains(name))
        .map(|(name, key_id)| {
            let marker = keys
                .current_marker(key_id)
                .map_err(|_| refused(*name, "the key manager does not hold the column's key"))?;
            Ok(Column {
                name,
                key_id,
                marker,
            })
        })
        .collect::<SqlResult<Vec<_>>>()?;
    if columns.is_empty() {
        return Ok(None);
    }
    Ok(Some((keys, columns)))
}

/// Whether a row holds a value without its column's marker, the markers bound from `$1`.
fn stale_predicate(columns: &[Column]) -> String {
    let any: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(at, column)| {
            let name = column.name;
            format!("({name} IS NOT NULL AND strpos({name}, ${}) = 0)", at + 1)
        })
        .collect();
    any.join(" OR ")
}

/// The rows of `table` with a stale value, in key order, `limit` of them: after the key bound
/// behind the markers when `resumed`.
fn scan_sql<M: SqlModel>(table: &str, columns: &[Column], resumed: bool, limit: usize) -> String {
    let key = M::KEY_COLUMNS.join(", ");
    let after = if resumed {
        let bound: Vec<String> = (1..=M::KEY_COLUMNS.len())
            .map(|at| format!("${}", columns.len() + at))
            .collect();
        format!(" AND ({key}) > ({})", bound.join(", "))
    } else {
        String::new()
    };
    format!(
        "SELECT * FROM {table} WHERE ({}){after} ORDER BY {key} LIMIT {limit}",
        stale_predicate(columns)
    )
}

/// The update that stores a row's new envelopes if it still holds the old ones: the new
/// envelopes bound first, then the key, then the old envelopes.
fn swap_sql<M: SqlModel>(table: &str, changed: &[&'static str]) -> String {
    let set: Vec<String> = changed
        .iter()
        .enumerate()
        .map(|(at, column)| format!("{column} = ${}", at + 1))
        .collect();
    let key = M::KEY_COLUMNS.iter().enumerate();
    let key = key.map(|(at, column)| format!("{column} = ${}", changed.len() + at + 1));
    let from = changed.len() + M::KEY_COLUMNS.len();
    let old = changed.iter().enumerate();
    let old = old.map(|(at, column)| format!("{column} = ${}", from + at + 1));
    let held: Vec<String> = key.chain(old).collect();
    format!(
        "UPDATE {table} SET {} WHERE {}",
        set.join(", "),
        held.join(" AND ")
    )
}

/// The key of `row`.
pub(super) fn key_of<M: SqlModel>(row: &PgRow) -> SqlResult<Vec<RawValue>> {
    M::KEY_COLUMNS
        .iter()
        .map(|column| RawValue::read(row, column))
        .collect()
}

/// The rows of a scan with a value that opened, each sealed again; the values that did not
/// open are counted in `report`.
fn opened<M>(
    keys: &KeyManager,
    columns: &[Column],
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
            if let Some(new) = resealed::<M>(keys, column, &old, parts.as_ref(), report) {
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

/// `old` sealed again under the column's current key, for the row bound to `parts`; `None`
/// when it is current after all, or was counted in `report` as not opened.
fn resealed<M: SqlModel>(
    keys: &KeyManager,
    column: &Column,
    old: &str,
    parts: Option<&RowParts>,
    report: &mut ResealReport,
) -> Option<String> {
    let refused = |report: &mut ResealReport, why: &str| {
        warn!(
            table = M::TABLE,
            column = column.name,
            why,
            "a stale value was not opened; it is left as it is"
        );
        report.record_refused();
    };
    match keys.seal_state(column.key_id, old) {
        Ok(SealState::Stale) => {}
        Ok(SealState::NotHeld {
            key_id,
            key_version,
        }) => {
            warn!(
                table = M::TABLE,
                column = column.name,
                key_id,
                key_version,
                "a stale value names a key that is not held; it is left as it is"
            );
            report.record_not_held(&key_id, key_version);
            return None;
        }
        Ok(_) => return None,
        Err(_) => {
            refused(report, "it is no envelope");
            return None;
        }
    }
    let Some(parts) = parts else {
        refused(report, "the columns it is bound to could not be read");
        return None;
    };
    let binding = RowBinding::new(M::TABLE, column.name, parts);
    keys.reseal(column.key_id, old, &binding)
        .map_err(|_| refused(report, "it does not authenticate for its row"))
        .ok()
}

impl<M> SqlRepository<M>
where
    M: BoundTo<SqlDb> + SqlModel + Model + FromRow + ToRow + Send + Sync,
{
    /// How many rows hold at least one `Secret` value that is **stale**: not under its
    /// column's key id at the version the key manager holds as that key's current one. Zero
    /// means no row of this table needs an older version, or a key no column names any more.
    ///
    /// One statement, answered by the engine from the envelopes' headers: nothing is decrypted
    /// and no value leaves it. Soft-deleted rows are counted.
    ///
    /// `fun keys stale` asks it of every model an app's migrate binary lists, and
    /// `fun keys reseal` runs [`reseal`](Self::reseal) over them, with the app's key manager:
    /// that is the way to retire a key, and this the call behind it.
    ///
    /// # Errors
    ///
    /// [`SqlError::ResealRefused`] when `M` has a `Secret` column and the repository no key
    /// manager, or the manager does not hold the key a column names; otherwise the engine's
    /// error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stale(&self) -> SqlResult<u64> {
        let Some((_, columns)) = secret_columns::<M>(self.key_manager.as_deref())? else {
            return Ok(0);
        };
        self.timed("stale", async {
            let table = self.schema.qualify(M::TABLE);
            let predicate = stale_predicate(&columns);
            let count = format!("SELECT COUNT(*) FROM {table} WHERE {predicate}");
            let mut query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count));
            for column in &columns {
                query = query.bind(column.marker.clone());
            }
            let stale = query
                .fetch_one(&mut *self.connector.acquire().await?)
                .await?;
            Ok(u64::try_from(stale).unwrap_or_default())
        })
        .await
    }

    /// Seals every [stale](Self::stale) value again, under its column's key id at that key's
    /// current version, and reports what it did.
    ///
    /// Each value is opened with the held key its envelope names, sealed for the same row and
    /// column, and stored in place of the old envelope. The run pages over the stale rows in
    /// primary-key order, [`batch_size`](ResealOptions::with_batch_size) rows a batch, and
    /// stores each batch in a transaction of its own. It can be stopped at any batch and run
    /// again, and a run that finds nothing stale writes nothing. Soft-deleted rows are
    /// resealed too. Only the `Secret` columns are written: no other column changes, and no
    /// hook or outbox row is produced.
    ///
    /// It is safe beside the application's own writes. A row's update names the old
    /// envelopes it read (`WHERE key AND column = old`), so a row another statement changed
    /// first matches nothing: it is left to that write, which sealed it under the current key
    /// itself, and its values are counted as [`skipped`](ResealReport::skipped). A batch the
    /// engine refuses as a serialization conflict is run again.
    ///
    /// A value whose envelope names a key or a version the manager does not hold is counted
    /// under [`not_held`](ResealReport::not_held) and left as it is, as is one that does not
    /// open; neither stops the run.
    ///
    /// # Errors
    ///
    /// As [`stale`](Self::stale). The batches committed before an error stay committed.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn reseal(&self, options: &ResealOptions) -> SqlResult<ResealReport> {
        let mut report = ResealReport::new();
        let Some((keys, columns)) = secret_columns::<M>(self.key_manager.as_deref())? else {
            report.mark_complete();
            return Ok(report);
        };
        let mut after = None;
        while options.allows_another_batch(report.batches()) {
            let scan = self.stale_rows(&columns, after.as_deref(), options.batch_size());
            let rows = self.timed("reseal_scan", scan).await?;
            let Some(last) = rows.last() else {
                report.mark_complete();
                break;
            };
            after = Some(key_of::<M>(last)?);
            let failed = report.failed();
            let rewrites = opened::<M>(keys, &columns, &rows, &mut report)?;
            let read: usize = rewrites.iter().map(|row| row.columns.len()).sum();
            let read = u64::try_from(read).unwrap_or(u64::MAX);
            let rewritten = self.timed("reseal", self.rewrite(&rewrites)).await?;
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                batch = report.batches(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                failed = report.failed() - failed,
                "resealed a batch"
            );
            if rows.len() < options.batch_size() {
                report.mark_complete();
                break;
            }
        }
        Ok(report)
    }

    /// One batch of rows with a stale value, after the key `after`.
    async fn stale_rows(
        &self,
        columns: &[Column],
        after: Option<&[RawValue]>,
        limit: usize,
    ) -> SqlResult<Vec<PgRow>> {
        let table = self.schema.qualify(M::TABLE);
        let mut query = pg_query(scan_sql::<M>(&table, columns, after.is_some(), limit));
        for column in columns {
            query = query.bind(column.marker.clone());
        }
        for value in after.into_iter().flatten() {
            query = query.bind(value.clone());
        }
        Ok(query
            .fetch_all(&mut *self.connector.acquire().await?)
            .await?)
    }

    /// Stores `rewrites` in one transaction, run again while the engine asks for it, and says
    /// how many values it stored.
    pub(super) async fn rewrite(&self, rewrites: &[Rewrite]) -> SqlResult<u64> {
        if rewrites.is_empty() {
            return Ok(0);
        }
        let mut attempt = 1;
        loop {
            match self.rewrite_once(rewrites).await {
                Err(error) if attempt < WRITE_ATTEMPTS && error.should_retry_in_process() => {
                    warn!(
                        attempt,
                        code = error.error_code(),
                        "a reseal batch is run again"
                    );
                    attempt += 1;
                }
                outcome => return outcome,
            }
        }
    }

    /// One transaction that stores every row of `rewrites` that still holds its old envelopes.
    async fn rewrite_once(&self, rewrites: &[Rewrite]) -> SqlResult<u64> {
        let table = self.schema.qualify(M::TABLE);
        let mut conn = self.connector.acquire().await?;
        let mut tx = conn.begin().await?;
        let mut rewritten = 0_u64;
        for rewrite in rewrites {
            let changed: Vec<_> = rewrite.columns.iter().map(|(name, _, _)| *name).collect();
            let mut query = pg_query(swap_sql::<M>(&table, &changed));
            for (_, _, new) in &rewrite.columns {
                query = query.bind(new.clone());
            }
            for value in &rewrite.key {
                query = query.bind(value.clone());
            }
            for (_, old, _) in &rewrite.columns {
                query = query.bind(old.clone());
            }
            if query.execute(&mut *tx).await?.rows_affected() > 0 {
                rewritten += u64::try_from(changed.len()).unwrap_or(u64::MAX);
            }
        }
        tx.commit().await?;
        Ok(rewritten)
    }
}

impl<M> RepositoryReseal<M, SqlDb> for SqlRepository<M>
where
    M: BoundTo<SqlDb> + SqlModel + Model + FromRow + ToRow + Send + Sync,
{
    async fn stale(&self) -> DatabaseResult<u64> {
        Ok(Self::stale(self).await?)
    }

    async fn reseal(&self, options: &ResealOptions) -> DatabaseResult<ResealReport> {
        Ok(Self::reseal(self, options).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Account;
    impl Model for Account {
        const TYPE_NAME: &'static str = "Account";

        fn secret_columns() -> &'static [(&'static str, &'static str)] {
            &[("email", "pii"), ("notes", "default")]
        }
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

    fn keys() -> KeyManager {
        KeyManager::builder()
            .with_local_key("pii", &[1; 32])
            .with_local_key("default", &[2; 32])
            .build()
            .expect("keys")
    }

    fn columns(keys: &KeyManager) -> Vec<Column> {
        let ready = secret_columns::<Account>(Some(keys)).expect("ready");
        ready.expect("the model has secrets").1
    }

    #[test]
    fn a_model_with_secrets_needs_a_key_manager_that_holds_their_keys() {
        let none = secret_columns::<Account>(None).map(|_| ());
        let no_manager = none.expect_err("no key manager");
        assert_eq!(no_manager.error_code(), "SQL_021");

        let only_pii = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let only_pii = only_pii.build().expect("keys");
        let refused = secret_columns::<Account>(Some(&only_pii)).map(|_| ());
        assert!(matches!(
            refused,
            Err(SqlError::ResealRefused {
                table: "accounts",
                column: "notes",
                ..
            })
        ));
    }

    #[test]
    fn a_row_is_stale_when_a_value_lacks_its_columns_marker() {
        let keys = keys();
        let columns = columns(&keys);
        assert_eq!(columns[0].marker, "\"key_id\":\"pii\",\"key_version\":1,");
        assert_eq!(
            stale_predicate(&columns),
            "(email IS NOT NULL AND strpos(email, $1) = 0) OR \
             (notes IS NOT NULL AND strpos(notes, $2) = 0)"
        );
    }

    #[test]
    fn a_scan_pages_over_the_stale_rows_in_key_order() {
        let keys = keys();
        let columns = columns(&keys);
        let first = scan_sql::<Account>("app.accounts", &columns, false, 500);
        assert!(first.starts_with("SELECT * FROM app.accounts WHERE ((email IS NOT NULL"));
        assert!(
            first.ends_with("= 0)) ORDER BY tenant, id LIMIT 500"),
            "{first}"
        );

        let next = scan_sql::<Account>("app.accounts", &columns, true, 500);
        let resumed = " AND (tenant, id) > ($3, $4) ORDER BY tenant, id LIMIT 500";
        assert!(next.ends_with(resumed), "{next}");
    }

    #[test]
    fn a_rewrite_stores_new_envelopes_only_over_the_ones_it_read() {
        assert_eq!(
            swap_sql::<Account>("app.accounts", &["email", "notes"]),
            "UPDATE app.accounts SET email = $1, notes = $2 \
             WHERE tenant = $3 AND id = $4 AND email = $5 AND notes = $6"
        );
    }
}
