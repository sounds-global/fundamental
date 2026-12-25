//! Rebinding a YSQL model's stored ciphertexts: while the model changes the columns its
//! encrypted fields are sealed to (`#[model(rebinding)]`), the values still sealed to the
//! columns before are sealed again to the new ones, where they are.

use fundamental_core::Model;
use fundamental_core::model::{BoundTo, ENVELOPE_PATTERN, SqlDb, SqlModel};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{BindingHint, KeyManager, RowBinding, RowParts};
use sqlx::Row;
use sqlx::postgres::PgRow;
use tracing::{info, instrument, warn};

use super::SqlRepository;
use super::in_place::scan_sql;
use super::reseal::{RawValue, Rewrite, key_of};
use crate::query::pg_query;
use crate::{FromRow, SqlError, SqlResult, ToRow};

/// What a row with a value still sealed to the columns before matches: an envelope (`$1`)
/// without the mark of the new binding (`$2`).
fn pending(columns: &[(&'static str, &'static str)]) -> String {
    let any: Vec<String> = columns
        .iter()
        .map(|(column, _)| format!("({column} ~ $1 AND {column} !~ $2)"))
        .collect();
    any.join(" OR ")
}

/// `old` sealed to the new columns of its row and marked so; `None` when it carries the
/// mark already, or was counted in `report` as left where it is.
fn rebound<M: SqlModel>(
    (keys, hint): (&KeyManager, BindingHint<'_>),
    column: &'static str,
    old: &str,
    parts: Option<&(RowParts, RowParts)>,
    report: &mut ResealReport,
) -> Option<String> {
    if hint.marks(old) {
        return None;
    }
    let mut refused = |why: &str| {
        warn!(
            table = M::TABLE,
            column, why, "a stored value was not rebound; it is left as it is"
        );
        report.record_refused();
    };
    let Some((before, now)) = parts else {
        refused("the columns it is bound to could not be read");
        return None;
    };
    let from = RowBinding::new(M::TABLE, column, before);
    let to = RowBinding::new(M::TABLE, column, now);
    // One sealed to the new columns without the mark, as code deployed after the rebinding
    // ended writes it, is sealed again and marked.
    keys.rebind(old, &from, &to)
        .or_else(|_| keys.rebind(old, &to, &to))
        .map(|sealed| hint.mark(sealed))
        .map_err(|_| refused("it opens for its row under neither binding with a held key"))
        .ok()
}

/// The rows of a scan with a value that was rebound; the values left where they are are
/// counted in `report`.
fn rewrites<M>(
    keys: (&KeyManager, BindingHint<'_>),
    rows: &[PgRow],
    report: &mut ResealReport,
) -> SqlResult<Vec<Rewrite>>
where
    M: Model + SqlModel + FromRow,
{
    let mut rewrites = Vec::with_capacity(rows.len());
    for row in rows {
        let parts = M::row_bound_parts_before(row)
            .and_then(|before| Ok((before, M::row_bound_parts(row)?)))
            .ok();
        let mut changed = Vec::new();
        for (column, _) in M::secret_columns() {
            let Some(old) = row.try_get::<Option<String>, _>(*column)? else {
                continue;
            };
            if let Some(new) = rebound::<M>(keys, column, &old, parts.as_ref(), report) {
                changed.push((*column, old, new));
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
    /// How many rows hold a value still sealed to the columns before, while the model is
    /// rebinding (`#[model(rebinding)]`). Zero means [`rebind`](Self::rebind) has nothing
    /// left to do, and `rebinding` can be removed; a model that is not rebinding answers
    /// zero.
    ///
    /// One statement, answered by the engine from the mark every envelope sealed to the new
    /// columns carries: nothing is decrypted, so it needs no key manager. Soft-deleted rows
    /// are counted.
    ///
    /// # Errors
    ///
    /// The engine's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn rebind_pending(&self) -> SqlResult<u64> {
        let Some(id) = M::rebinding() else {
            return Ok(0);
        };
        self.timed("rebind_pending", async {
            let table = self.schema.qualify(M::TABLE);
            let predicate = pending(M::secret_columns());
            let count = format!("SELECT COUNT(*) FROM {table} WHERE {predicate}");
            let pending = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count))
                .bind(ENVELOPE_PATTERN)
                .bind(BindingHint::new(id).pattern())
                .fetch_one(&mut *self.connector.acquire().await?)
                .await?;
            Ok(u64::try_from(pending).unwrap_or_default())
        })
        .await
    }

    /// Seals every value still sealed to the columns before to the new ones, while the model
    /// is rebinding (`#[model(rebinding)]`), and reports what it did.
    ///
    /// Each value is opened with the held key its envelope names, for the columns its row
    /// was bound to before, sealed under that key's current version for the columns the
    /// model binds now, and stored with the mark of the new binding in place of the old
    /// envelope. The run pages over the rows without the mark in primary-key order,
    /// [`batch_size`](ResealOptions::with_batch_size) rows a batch, and stores each batch in
    /// a transaction of its own. It can be stopped at any batch and run again, and a run
    /// that finds nothing to rebind writes nothing. Soft-deleted rows are rebound too. Only
    /// the encrypted columns are written, and no hook or outbox row is produced.
    ///
    /// It is safe beside the application's own writes. A row's update names the envelopes it
    /// read (`WHERE key AND column = old`), so a row another statement changed first matches
    /// nothing: it is left to that write, which sealed it to the new columns itself, and its
    /// values are counted as [`skipped`](ResealReport::skipped).
    ///
    /// Code deployed before the model was `rebinding` keeps sealing to the columns before,
    /// without the mark, and cannot open what this run wrote. Run this once no such code is
    /// left; what it wrote meanwhile is found by [`rebind_pending`](Self::rebind_pending)
    /// and by the migration that ends the rebinding, which refuses while one remains.
    ///
    /// A value that opens under neither binding, or names a key the manager does not hold,
    /// is counted as [`failed`](ResealReport::failed) and left as it is.
    ///
    /// # Errors
    ///
    /// [`SqlError::ResealRefused`] when `M` is rebinding and the repository has no key
    /// manager; otherwise the engine's error. The batches committed before an error stay
    /// committed.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn rebind(&self, options: &ResealOptions) -> SqlResult<ResealReport> {
        let mut report = ResealReport::new();
        let Some(id) = M::rebinding() else {
            report.mark_complete();
            return Ok(report);
        };
        let hint = BindingHint::new(id);
        let keys = self.key_manager.as_deref();
        let keys = keys.ok_or_else(|| SqlError::ResealRefused {
            table: M::TABLE,
            column: M::secret_columns()
                .first()
                .map_or("", |(column, _)| *column),
            reason: "the repository has no key manager",
        })?;
        let mut after = None;
        while options.allows_another_batch(report.batches()) {
            let scan = self.unmarked(hint, after.as_deref(), options.batch_size());
            let rows = self.timed("rebind_scan", scan).await?;
            let Some(last) = rows.last() else {
                report.mark_complete();
                break;
            };
            after = Some(key_of::<M>(last)?);
            let rewrites = rewrites::<M>((keys, hint), &rows, &mut report)?;
            let read: usize = rewrites.iter().map(|row| row.columns.len()).sum();
            let read = u64::try_from(read).unwrap_or(u64::MAX);
            let rewritten = self.timed("rebind", self.rewrite(&rewrites)).await?;
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                batch = report.batches(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                "rebound a batch of stored values"
            );
            if rows.len() < options.batch_size() {
                report.mark_complete();
                break;
            }
        }
        Ok(report)
    }

    /// One batch of rows with a value that lacks the mark, after the key `after`.
    async fn unmarked(
        &self,
        hint: BindingHint<'_>,
        after: Option<&[RawValue]>,
        limit: usize,
    ) -> SqlResult<Vec<PgRow>> {
        let table = self.schema.qualify(M::TABLE);
        let pending = pending(M::secret_columns());
        let scan = scan_sql::<M>(&table, &pending, after.map(|_| 3), limit);
        let mut query = pg_query(scan).bind(ENVELOPE_PATTERN).bind(hint.pattern());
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
    use fundamental_db::ResealReport;
    use fundamental_encryption::{
        BindingHint, EncryptedString, KeyManager, RowBinding, RowParts, decode_envelope,
        encode_envelope,
    };

    use super::{pending, rebound};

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
        const KEY_COLUMNS: &'static [&'static str] = &["id"];
    }

    const ID: &str = "9f2c11d07a3b5e68";

    fn keys() -> KeyManager {
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        keys.build().expect("keys")
    }

    /// The columns before (`id`, `region`) and the new ones (`id`).
    fn parts() -> (RowParts, RowParts) {
        let id = ("id", Some(b"7".to_vec()));
        (vec![id.clone(), ("region", Some(b"eu".to_vec()))], vec![id])
    }

    fn sealed(keys: &KeyManager, parts: &RowParts) -> String {
        let row = RowBinding::new("accounts", "token", parts);
        encode_envelope(
            &keys
                .encrypt_string("078-05-1120", "pii", &row)
                .expect("sealed"),
        )
    }

    fn opens(keys: &KeyManager, stored: &str, parts: &RowParts) -> bool {
        let row = RowBinding::new("accounts", "token", parts);
        let read: EncryptedString = decode_envelope(stored).expect("an envelope");
        keys.decrypt_string(&read, &row).is_ok()
    }

    #[test]
    fn a_row_is_pending_while_an_envelope_lacks_the_mark() {
        assert_eq!(
            pending(&[("token", "pii"), ("note", "pii")]),
            "(token ~ $1 AND token !~ $2) OR (note ~ $1 AND note !~ $2)"
        );
    }

    #[test]
    fn a_value_sealed_to_the_columns_before_is_sealed_to_the_new_ones_and_marked() {
        let (keys, hint, parts) = (keys(), BindingHint::new(ID), parts());
        let old = sealed(&keys, &parts.0);
        let mut report = ResealReport::new();

        let run = (&keys, hint);
        let new = rebound::<Account>(run, "token", &old, Some(&parts), &mut report);
        let new = new.expect("rebound");

        assert!(hint.marks(&new), "{new}");
        assert!(opens(&keys, &new, &parts.1) && !opens(&keys, &new, &parts.0));
        assert_eq!(
            rebound::<Account>(run, "token", &new, Some(&parts), &mut report),
            None,
            "a marked value is left"
        );
        assert_eq!(report.failed(), 0);
    }

    #[test]
    fn a_value_sealed_to_the_new_columns_without_the_mark_is_marked() {
        let (keys, hint, parts) = (keys(), BindingHint::new(ID), parts());
        let unmarked = sealed(&keys, &parts.1);
        let mut report = ResealReport::new();

        let run = (&keys, hint);
        let new = rebound::<Account>(run, "token", &unmarked, Some(&parts), &mut report);
        let new = new.expect("marked");

        assert!(hint.marks(&new) && opens(&keys, &new, &parts.1));
    }

    #[test]
    fn a_value_that_opens_under_neither_binding_is_counted_and_left() {
        let (keys, hint, parts) = (keys(), BindingHint::new(ID), parts());
        let other = vec![("id", Some(b"8".to_vec()))];
        let foreign = sealed(&keys, &other);
        let mut report = ResealReport::new();

        let run = (&keys, hint);
        assert_eq!(
            rebound::<Account>(run, "token", &foreign, Some(&parts), &mut report),
            None
        );
        assert_eq!(
            rebound::<Account>(run, "token", &foreign, None, &mut report),
            None
        );
        assert_eq!(report.failed(), 2);
    }
}
