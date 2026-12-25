//! [`SealRecords`]: where a keyspace keeps what its tables' encrypted columns hold.

use std::collections::BTreeMap;

use fundamental_db::migration::{SealGuard, SealRecord, SealStep};
use scylla::value::Row;
use tracing::{info, instrument};

use crate::pool::CqlPool;
use crate::{Cql, CqlError, CqlIdent, CqlResult, CqlValue, cql, ddl};

/// The records a keyspace's migrator keeps of its tables' encryption: for each table of a
/// model, which columns hold envelopes, all or some, what its ciphertexts are sealed to, and
/// a rebinding under way ([`SealRecord`]).
///
/// YCQL has no check constraint, and no table metadata a client can write: on YugabyteDB
/// 2026.1 `WITH comment = '…'` is accepted on `CREATE TABLE` and `ALTER TABLE` and stored
/// nowhere (`system_schema.tables.comment` stays null), `COMMENT ON` and `extensions` are
/// refused, and `system_schema` is read-only. So the record is a row of a table the framework
/// owns, [`TABLE`](Self::TABLE), beside the migration ledger: one row a table, its record as
/// one text, replaced by a conditional write that names the record it read
/// (`IF record = <old>`, or `IF NOT EXISTS` for the first), so two migrators never both
/// replace it.
///
/// Nothing in the store enforces what a record says. It is what the migrator compares the
/// models with before it applies anything, and a statement run against the keyspace beside
/// the migrator is not held to it.
#[derive(Debug, Clone, Copy)]
pub struct SealRecords;

impl SealRecords {
    /// The table the records are kept in, in the keyspace they describe.
    pub const TABLE: &'static str = "_fundamental_seal_records";

    /// Every record the keyspace keeps, by table. A keyspace from before records were kept
    /// has no table of them, and reads as one with none: reading makes nothing.
    ///
    /// # Errors
    ///
    /// [`CqlError::SealRecordUnreadable`] for a record that is not one the migrator wrote;
    /// otherwise the store's error.
    #[instrument(skip(pool), err(Debug))]
    pub async fn read(pool: &CqlPool) -> CqlResult<BTreeMap<String, SealRecord>> {
        let keyspace = keyspace(pool)?;
        let kept = cql!(
            "SELECT table_name FROM system_schema.tables \
             WHERE keyspace_name = ? AND table_name = ?"
        )
        .bind(CqlValue::Text(keyspace.clone()))
        .bind(CqlValue::Text(Self::TABLE.to_owned()))
        .idempotent();
        if pool.fetch_optional::<(String,)>(&kept).await?.is_none() {
            return Ok(BTreeMap::new());
        }
        let records = CqlIdent::qualified(&keyspace, Self::TABLE)?;
        let rows = pool
            .fetch_all::<(String, String)>(
                &cql!("SELECT table_name, record FROM {}", records).idempotent(),
            )
            .await?;
        rows.into_iter()
            .map(|(table, text)| match SealRecord::from_text(&text) {
                Ok(record) => Ok((table, record)),
                Err(error) => Err(CqlError::SealRecordUnreadable {
                    table,
                    reason: error.to_string(),
                }),
            })
            .collect()
    }

    /// How many rows of `table` count for `guard`: the whole table is read, the guard's
    /// columns alone, a page at a time, and each row judged here. Nothing is decrypted.
    ///
    /// # Errors
    ///
    /// [`CqlError::InvalidIdentifier`] for a table or column name that is no plain
    /// identifier; otherwise the store's error.
    #[instrument(skip(pool, guard), fields(?guard), err(Debug))]
    pub async fn count(pool: &CqlPool, table: &str, guard: &SealGuard) -> CqlResult<u64> {
        let table = CqlIdent::qualified(&keyspace(pool)?, table)?;
        let columns = guard
            .columns()
            .iter()
            .map(|column| CqlIdent::new(column).map(|column| column.as_cql().to_owned()))
            .collect::<CqlResult<Vec<_>>>()?;
        let scan = Cql::interpolated(format!("SELECT {} FROM {table}", columns.join(", ")));
        let counted = pool
            .cql()
            .count_rows::<Row>(&scan.idempotent(), |row| {
                let stored: Vec<Option<&str>> = row
                    .columns
                    .iter()
                    .map(|value| value.as_ref()?.as_text().map(String::as_str))
                    .collect();
                guard.counts(&stored)
            })
            .await?;
        Ok(counted)
    }

    /// Keeps the record `step` ends at, in place of the one it was planned against. A step
    /// with nothing pending writes nothing.
    ///
    /// # Errors
    ///
    /// [`CqlError::SealRecordChanged`] when the record is no longer the one the step was
    /// planned against; otherwise the store's error.
    #[instrument(skip(pool, step), fields(table = step.table()), err(Debug))]
    pub async fn keep(pool: &CqlPool, step: &SealStep) -> CqlResult<()> {
        if !step.is_pending() {
            return Ok(());
        }
        let records = Self::table(pool).await?;
        let table = CqlValue::Text(step.table().to_owned());
        let record = CqlValue::Text(step.record().to_text());
        let write = match step.replaces() {
            Some(old) => cql!(
                "UPDATE {} SET record = ?, recorded_at = toTimestamp(now()) \
                 WHERE table_name = ? IF record = ?",
                records
            )
            .bind(record)
            .bind(table)
            .bind(CqlValue::Text(old.to_text())),
            None => cql!(
                "INSERT INTO {} (table_name, record, recorded_at) \
                 VALUES (?, ?, toTimestamp(now())) IF NOT EXISTS",
                records
            )
            .bind(table)
            .bind(record),
        };
        if !pool.execute_conditional(&write).await? && !Self::holds(pool, &records, step).await? {
            return Err(CqlError::SealRecordChanged {
                table: step.table().to_owned(),
            });
        }
        info!(
            table = step.table(),
            adopted = step.replaces().is_none(),
            "recorded what the table's encrypted columns hold"
        );
        Ok(())
    }

    /// Whether the record kept of the step's table is already the one the step ends at: a
    /// migrator beside this one took the same step first.
    async fn holds(pool: &CqlPool, records: &CqlIdent, step: &SealStep) -> CqlResult<bool> {
        let kept = cql!("SELECT record FROM {} WHERE table_name = ?", records)
            .bind(CqlValue::Text(step.table().to_owned()))
            .idempotent();
        let kept = pool.fetch_optional::<(String,)>(&kept).await?;
        Ok(kept.is_some_and(|(record,)| record == step.record().to_text()))
    }

    /// The table of records, made when it is not there.
    async fn table(pool: &CqlPool) -> CqlResult<CqlIdent> {
        let records = CqlIdent::qualified(&keyspace(pool)?, Self::TABLE)?;
        pool.execute_ddl(&ddl!(
            "CREATE TABLE IF NOT EXISTS {} \
             (table_name text PRIMARY KEY, record text, recorded_at timestamp)",
            records
        ))
        .await?;
        Ok(records)
    }
}

/// The keyspace the pool's session uses.
fn keyspace(pool: &CqlPool) -> CqlResult<String> {
    let keyspace = pool.session().inner().get_keyspace();
    keyspace
        .map(|keyspace| keyspace.to_string())
        .ok_or_else(|| {
            CqlError::config("the session has no keyspace selected; its records need a keyspace")
        })
}
