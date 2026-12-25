//! Resealing a YCQL model's `Secret` columns under the keys they name today.

use fundamental_core::Model;
use fundamental_core::model::{BoundTo, CqlDb, CqlModel};
use fundamental_db::{DatabaseResult, RepositoryReseal, ResealOptions, ResealReport};
use fundamental_encryption::{KeyManager, RowBinding, RowParts, SealState};
use scylla::response::{PagingState, PagingStateResponse};
use scylla::value::{CqlValue, Row};
use tracing::{info, instrument, warn};

use super::{CqlRepository, parse_lwt_result};
use crate::{CqlError, CqlResult, FromRow, ToRow};

/// One `Secret` column, ready to be read.
struct Column {
    name: &'static str,
    /// The id of the key the column is sealed under today.
    key_id: &'static str,
    /// Where the column's envelope is in a scanned row.
    at: usize,
    /// Where the seconds the column still has to live are in a scanned row.
    ttl_at: usize,
}

/// One stale value that opened, and what replaces it.
struct Rewrite {
    column: &'static str,
    key: Vec<CqlValue>,
    old: String,
    new: String,
    /// The seconds the stored value still has to live, which the new one is written with.
    ttl: Option<i32>,
}

/// What a reseal reads of `M`: its `Secret` columns, and where its key is in a scanned row.
struct Layout {
    columns: Vec<Column>,
    /// The key columns, partition key first, each with its place in a scanned row.
    key: Vec<(&'static str, usize)>,
}

impl Layout {
    /// The layout of `M`, or `None` for a model with no `Secret` column.
    fn of<M: Model + CqlModel + ToRow>() -> CqlResult<Option<Self>> {
        if M::secret_columns().is_empty() {
            return Ok(None);
        }
        let place = |name: &'static str| {
            let at = M::columns().iter().position(|column| *column == name);
            at.ok_or_else(|| CqlError::row_conversion(format!("{} has no column {name}", M::TABLE)))
        };
        let width = M::columns().len();
        let columns = M::secret_columns()
            .iter()
            .enumerate()
            .map(|(index, (name, key_id))| {
                Ok(Column {
                    name,
                    key_id,
                    at: place(name)?,
                    ttl_at: width + index,
                })
            })
            .collect::<CqlResult<_>>()?;
        let key = M::partition_key_columns()
            .iter()
            .chain(M::clustering_key_columns())
            .map(|name| Ok((*name, place(name)?)))
            .collect::<CqlResult<_>>()?;
        Ok(Some(Self { columns, key }))
    }

    /// The whole table in field order, then the seconds each `Secret` column has left.
    fn scan_cql<M: ToRow>(&self, table: &str) -> String {
        let ttls = self
            .columns
            .iter()
            .map(|column| format!("TTL({})", column.name));
        let ttls: Vec<String> = ttls.collect();
        format!(
            "SELECT {}, {} FROM {table}",
            M::columns().join(", "),
            ttls.join(", ")
        )
    }

    /// The conditional write that stores `column`'s new envelope over the old one: bound are
    /// the seconds to live when `expiring`, the new envelope, the key, then the old envelope.
    fn swap_cql(&self, table: &str, column: &str, expiring: bool) -> String {
        let using = if expiring { " USING TTL ?" } else { "" };
        let key: Vec<String> = self
            .key
            .iter()
            .map(|(name, _)| format!("{name} = ?"))
            .collect();
        format!(
            "UPDATE {table}{using} SET {column} = ? WHERE {} IF {column} = ?",
            key.join(" AND ")
        )
    }

    /// The key of `row`.
    fn key_of(&self, row: &Row) -> CqlResult<Vec<CqlValue>> {
        self.key
            .iter()
            .map(|(name, at)| {
                row.columns.get(*at).cloned().flatten().ok_or_else(|| {
                    CqlError::row_conversion(format!("a scanned row has no key column {name}"))
                })
            })
            .collect()
    }
}

/// The envelope `row` holds under `column`, if it holds one.
fn stored<'r>(row: &'r Row, column: &Column) -> Option<&'r str> {
    let value = row.columns.get(column.at)?.as_ref()?;
    value.as_text().map(String::as_str)
}

/// The seconds `column` of `row` still has to live, when it expires.
fn ttl_of(row: &Row, column: &Column) -> Option<i32> {
    match row.columns.get(column.ttl_at)?.as_ref()? {
        CqlValue::Int(seconds) => Some(*seconds),
        CqlValue::BigInt(seconds) => i32::try_from(*seconds).ok(),
        _ => None,
    }
}

/// The key manager a reseal of `M` needs, once it holds the key of every column.
fn keys_for<'k, M: Model + CqlModel>(
    keys: Option<&'k KeyManager>,
    columns: &[Column],
) -> CqlResult<&'k KeyManager> {
    let refused = |column, reason| CqlError::ResealRefused {
        table: M::TABLE,
        column,
        reason,
    };
    let first = columns.first().map_or("", |column| column.name);
    let keys = keys.ok_or_else(|| refused(first, "the repository has no key manager"))?;
    for column in columns {
        keys.current_marker(column.key_id).map_err(|_| {
            refused(
                column.name,
                "the key manager does not hold the column's key",
            )
        })?;
    }
    Ok(keys)
}

/// Whether `row` holds at least one value that is not under its column's current key.
fn is_stale(keys: &KeyManager, columns: &[Column], row: &Row) -> bool {
    columns.iter().any(|column| {
        stored(row, column).is_some_and(|envelope| {
            !matches!(
                keys.seal_state(column.key_id, envelope),
                Ok(SealState::Current)
            )
        })
    })
}

/// `old` sealed again under the column's current key, for the row bound to `parts`; `None`
/// when it is current, or was counted in `report` as not opened.
fn resealed<M: CqlModel>(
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

/// The stale values of a page that opened, each sealed again; the others are counted in
/// `report`.
fn opened<M>(
    keys: &KeyManager,
    layout: &Layout,
    rows: &[Row],
    report: &mut ResealReport,
) -> CqlResult<Vec<Rewrite>>
where
    M: CqlModel + FromRow,
{
    let mut rewrites = Vec::new();
    for row in rows {
        if !is_stale(keys, &layout.columns, row) {
            continue;
        }
        let parts = M::row_bound_parts(&row.columns).ok();
        for column in &layout.columns {
            let Some(old) = stored(row, column) else {
                continue;
            };
            if let Some(new) = resealed::<M>(keys, column, old, parts.as_ref(), report) {
                rewrites.push(Rewrite {
                    column: column.name,
                    key: layout.key_of(row)?,
                    old: old.to_owned(),
                    new,
                    ttl: ttl_of(row, column),
                });
            }
        }
    }
    Ok(rewrites)
}

impl<M> CqlRepository<M>
where
    M: BoundTo<CqlDb> + CqlModel + Model + ToRow + FromRow + Send + Sync,
{
    /// How many rows hold at least one `Secret` value that is **stale**: not under its
    /// column's key id at the version the key manager holds as that key's current one. Zero
    /// means no row of this table needs an older version, or a key no column names any more.
    ///
    /// YCQL cannot ask an envelope for the key it names, so this reads the whole table, a
    /// page at a time, and reads each envelope's header here: nothing is decrypted, but every
    /// row crosses the wire. Soft-deleted rows are counted.
    ///
    /// `fun keys stale` asks it of every model an app's migrate binary lists, and
    /// `fun keys reseal` runs [`reseal`](Self::reseal) over them, with the app's key manager:
    /// that is the way to retire a key, and this the call behind it.
    ///
    /// # Errors
    ///
    /// [`CqlError::ResealRefused`] when `M` has a `Secret` column and the repository no key
    /// manager, or the manager does not hold the key a column names; otherwise the store's
    /// error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stale(&self) -> CqlResult<u64> {
        let Some(layout) = Layout::of::<M>()? else {
            return Ok(0);
        };
        let keys = keys_for::<M>(self.key_manager.as_deref(), &layout.columns)?;
        let mut stale = 0_u64;
        let mut paging = PagingState::start();
        loop {
            let page = self.scan_page(&layout, ResealOptions::DEFAULT_BATCH_SIZE, paging);
            let (rows, next) = self.timed("stale", page).await?;
            let found = rows
                .iter()
                .filter(|row| is_stale(keys, &layout.columns, row));
            stale += u64::try_from(found.count()).unwrap_or(u64::MAX);
            match next {
                Some(state) => paging = state,
                None => return Ok(stale),
            }
        }
    }

    /// Seals every [stale](Self::stale) value again, under its column's key id at that key's
    /// current version, and reports what it did.
    ///
    /// Each value is opened with the held key its envelope names, sealed for the same row and
    /// column, and stored in place of the old envelope, with the seconds the old one still
    /// had to live. The run reads the whole table, [`batch_size`](ResealOptions::with_batch_size)
    /// rows a page, and a page is a batch. It can be stopped at any batch and run again, and
    /// a run that finds nothing stale writes nothing. Soft-deleted rows are resealed too.
    ///
    /// YCQL has no transaction over several rows, so a batch is not one: each value is one
    /// conditional write (`UPDATE … SET column = new WHERE key IF column = old`), applied or
    /// not on its own. That condition is what makes the run safe beside the application's
    /// writes: a value another write changed first no longer equals the envelope that was
    /// read, so it is left to that write, which sealed it under the current key itself, and
    /// counted as [`skipped`](ResealReport::skipped).
    ///
    /// A value whose envelope names a key or a version the manager does not hold is counted
    /// under [`not_held`](ResealReport::not_held) and left as it is, as is one that does not
    /// open; neither stops the run.
    ///
    /// # Errors
    ///
    /// As [`stale`](Self::stale), and [`CqlError::LwtUnconfirmed`] when the store did not say
    /// whether a write applied. The values written before an error stay written.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn reseal(&self, options: &ResealOptions) -> CqlResult<ResealReport> {
        let mut report = ResealReport::new();
        let Some(layout) = Layout::of::<M>()? else {
            report.mark_complete();
            return Ok(report);
        };
        let keys = keys_for::<M>(self.key_manager.as_deref(), &layout.columns)?;
        let mut paging = PagingState::start();
        while options.allows_another_batch(report.batches()) {
            let page = self.scan_page(&layout, options.batch_size(), paging);
            let (rows, next) = self.timed("reseal_scan", page).await?;
            let failed = report.failed();
            let rewrites = opened::<M>(keys, &layout, &rows, &mut report)?;
            let read = u64::try_from(rewrites.len()).unwrap_or(u64::MAX);
            let rewritten = self.timed("reseal", self.rewrite(&layout, &rewrites));
            let rewritten = rewritten.await?;
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                batch = report.batches(),
                rows = rows.len(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                failed = report.failed() - failed,
                "resealed a batch"
            );
            let Some(state) = next else {
                report.mark_complete();
                break;
            };
            paging = state;
        }
        Ok(report)
    }

    /// One page of the table, and where the next one starts when there is one.
    async fn scan_page(
        &self,
        layout: &Layout,
        size: usize,
        paging: PagingState,
    ) -> CqlResult<(Vec<Row>, Option<PagingState>)> {
        let table = crate::row::qualify(&self.keyspace, M::TABLE);
        let mut scan = self.prepared_read(&layout.scan_cql::<M>(&table)).await?;
        scan.set_page_size(i32::try_from(size).unwrap_or(i32::MAX));
        let (result, next) = self
            .session
            .inner()
            .execute_single_page(&scan, (), paging)
            .await
            .map_err(|error| CqlError::Query(Box::new(error)))?;
        let rows = result
            .into_rows_result()
            .map_err(|error| CqlError::Paged(error.to_string()))?;
        let rows = rows
            .rows::<Row>()
            .map_err(|error| CqlError::row_conversion(error.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| CqlError::row_conversion(error.to_string()))?;
        let next = match next {
            PagingStateResponse::HasMorePages { state } => Some(state),
            PagingStateResponse::NoMorePages => None,
        };
        Ok((rows, next))
    }

    /// Stores each of `rewrites` whose old envelope is still the stored one, and says how
    /// many that was.
    async fn rewrite(&self, layout: &Layout, rewrites: &[Rewrite]) -> CqlResult<u64> {
        let table = crate::row::qualify(&self.keyspace, M::TABLE);
        let mut rewritten = 0_u64;
        for rewrite in rewrites {
            let cql = layout.swap_cql(&table, rewrite.column, rewrite.ttl.is_some());
            let swap = self.prepared_write(&cql).await?;
            let mut values = Vec::with_capacity(rewrite.key.len() + 3);
            values.extend(rewrite.ttl.map(CqlValue::Int));
            values.push(CqlValue::Text(rewrite.new.clone()));
            values.extend(rewrite.key.iter().cloned());
            values.push(CqlValue::Text(rewrite.old.clone()));
            let result = self
                .session
                .inner()
                .execute_unpaged(&swap, &values)
                .await
                .map_err(|error| CqlError::Query(Box::new(error)))?;
            if parse_lwt_result(result)? {
                rewritten += 1;
            }
        }
        Ok(rewritten)
    }
}

impl<M> RepositoryReseal<M, CqlDb> for CqlRepository<M>
where
    M: BoundTo<CqlDb> + CqlModel + Model + ToRow + FromRow + Send + Sync,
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

    /// A table keyed by `(tenant, name)`, with one `Secret` column, `token`, read third.
    fn layout() -> Layout {
        let token = Column {
            name: "token",
            key_id: "pii",
            at: 2,
            ttl_at: 3,
        };
        Layout {
            columns: vec![token],
            key: vec![("tenant", 0), ("name", 1)],
        }
    }

    fn row(token: Option<&str>, ttl: Option<CqlValue>) -> Row {
        let text = |value: &str| Some(CqlValue::Text(value.to_owned()));
        Row {
            columns: vec![text("acme"), text("a"), token.and_then(text), ttl],
        }
    }

    #[test]
    fn a_rewrite_stores_a_new_envelope_only_over_the_one_it_read() {
        assert_eq!(
            layout().swap_cql("app.accounts", "token", false),
            "UPDATE app.accounts SET token = ? WHERE tenant = ? AND name = ? IF token = ?"
        );
    }

    #[test]
    fn a_rewrite_of_a_value_that_expires_keeps_its_time_to_live() {
        let swap = layout().swap_cql("app.accounts", "token", true);
        assert!(
            swap.starts_with("UPDATE app.accounts USING TTL ? SET token = ?"),
            "{swap}"
        );
    }

    #[test]
    fn a_scanned_row_gives_its_key_its_envelope_and_its_time_to_live() {
        let layout = layout();
        let expiring = row(Some("sealed"), Some(CqlValue::Int(60)));
        let key = layout.key_of(&expiring).expect("a key");
        assert_eq!(key.len(), 2);
        assert_eq!(stored(&expiring, &layout.columns[0]), Some("sealed"));
        assert_eq!(ttl_of(&expiring, &layout.columns[0]), Some(60));

        let absent = row(None, None);
        assert_eq!(stored(&absent, &layout.columns[0]), None);
        assert_eq!(ttl_of(&absent, &layout.columns[0]), None);
    }

    #[test]
    fn a_row_is_stale_when_a_value_is_not_under_its_columns_current_key() {
        let old = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let old = old.build().expect("keys");
        let parts: RowParts = Vec::new();
        let binding = RowBinding::new("accounts", "token", &parts);
        let sealed = seed(&old, &binding);
        let columns = layout().columns;
        assert!(!is_stale(&old, &columns, &row(Some(&sealed), None)));
        assert!(
            !is_stale(&old, &columns, &row(None, None)),
            "absent is not stale"
        );
        assert!(is_stale(&old, &columns, &row(Some("no envelope"), None)));

        let algorithm = fundamental_encryption::EncryptionAlgorithm::default();
        let rotated = KeyManager::builder()
            .with_local_key("pii", &[1; 32])
            .with_key_version("pii", 2, &[2; 32], algorithm);
        let rotated = rotated.build().expect("keys");
        assert!(is_stale(&rotated, &columns, &row(Some(&sealed), None)));
    }

    /// An envelope of `keys` for `binding`.
    fn seed(keys: &KeyManager, binding: &RowBinding<'_>) -> String {
        let sealed = keys
            .encrypt_string("secret", "pii", binding)
            .expect("sealed");
        fundamental_encryption::encode_envelope(&sealed)
    }
}
