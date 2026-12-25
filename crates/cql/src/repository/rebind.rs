//! Rebinding a YCQL model's stored ciphertexts: while the model changes the columns its
//! encrypted fields are sealed to (`#[model(rebinding)]`), the values still sealed to the
//! columns before are sealed again to the new ones, where they are.

use fundamental_core::Model;
use fundamental_core::model::{BoundTo, CqlDb, CqlModel, is_envelope};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{BindingHint, KeyManager, RowBinding, RowParts};
use scylla::value::Row;
use tracing::{instrument, warn};

use super::CqlRepository;
use super::reseal::{Column, Layout, Rewrite, stored};
use crate::{CqlError, CqlResult, FromRow, ToRow};

/// Whether `value` is still sealed to the columns before: an envelope without the mark of
/// the new binding.
fn is_pending(hint: BindingHint<'_>, value: &str) -> bool {
    is_envelope(value) && !hint.marks(value)
}

/// Whether `row` holds a value still sealed to the columns before.
fn holds_pending(hint: BindingHint<'_>, columns: &[Column], row: &Row) -> bool {
    let mut values = columns.iter().filter_map(|column| stored(row, column));
    values.any(|value| is_pending(hint, value))
}

/// `old` sealed to the new columns of its row and marked so; `None` when it carries the
/// mark already or is no envelope, or was counted in `report` as left where it is.
fn rebound<M: CqlModel>(
    (keys, hint): (&KeyManager, BindingHint<'_>),
    column: &'static str,
    old: &str,
    parts: Option<&(RowParts, RowParts)>,
    report: &mut ResealReport,
) -> Option<String> {
    if !is_pending(hint, old) {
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

/// The values of a page that were rebound; the ones left where they are are counted in
/// `report`.
fn rewrites<M>(
    keys: (&KeyManager, BindingHint<'_>),
    layout: &Layout,
    rows: &[Row],
    report: &mut ResealReport,
) -> CqlResult<Vec<Rewrite>>
where
    M: CqlModel + FromRow,
{
    let mut rewrites = Vec::new();
    for row in rows {
        if !holds_pending(keys.1, &layout.columns, row) {
            continue;
        }
        let parts = M::row_bound_parts_before(&row.columns)
            .and_then(|before| Ok((before, M::row_bound_parts(&row.columns)?)))
            .ok();
        for column in &layout.columns {
            let Some(old) = stored(row, column) else {
                continue;
            };
            if let Some(new) = rebound::<M>(keys, column.name, old, parts.as_ref(), report) {
                rewrites.push(Rewrite::of(layout, row, column, new)?);
            }
        }
    }
    Ok(rewrites)
}

impl<M> CqlRepository<M>
where
    M: BoundTo<CqlDb> + CqlModel + Model + ToRow + FromRow + Send + Sync,
{
    /// How many rows hold a value still sealed to the columns before, while the model is
    /// rebinding (`#[model(rebinding)]`). Zero means [`rebind`](Self::rebind) has nothing
    /// left to do, and `rebinding` can be removed; a model that is not rebinding answers
    /// zero.
    ///
    /// YCQL matches no pattern, so this reads the whole table, a page at a time, and looks
    /// here for the mark every envelope sealed to the new columns carries: every row crosses
    /// the wire. Nothing is decrypted, so it needs no key manager. Soft-deleted rows are
    /// counted.
    ///
    /// # Errors
    ///
    /// The store's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn rebind_pending(&self) -> CqlResult<u64> {
        let Some(id) = M::rebinding() else {
            return Ok(0);
        };
        let Some(layout) = Layout::of::<M>(M::secret_columns().iter().copied())? else {
            return Ok(0);
        };
        let hint = BindingHint::new(id);
        let pending = |row: &Row| holds_pending(hint, &layout.columns, row);
        self.count_rows("rebind_pending", &layout, pending).await
    }

    /// Seals every value still sealed to the columns before to the new ones, while the model
    /// is rebinding (`#[model(rebinding)]`), and reports what it did.
    ///
    /// Each value is opened with the held key its envelope names, for the columns its row
    /// was bound to before, sealed under that key's current version for the columns the
    /// model binds now, and stored with the mark of the new binding in place of the old
    /// envelope, with the seconds that one still had to live. The run reads the whole table,
    /// [`batch_size`](ResealOptions::with_batch_size) rows a page, and a page is a batch. It
    /// can be stopped at any batch and run again, and a run that finds nothing to rebind
    /// writes nothing. Soft-deleted rows are rebound too. Only the encrypted columns are
    /// written.
    ///
    /// YCQL has no transaction over several rows, so a batch is not one: each value is one
    /// conditional write (`UPDATE … SET column = new WHERE key IF column = old`). A value
    /// another write changed first no longer equals the envelope that was read, so it is
    /// left to that write, which sealed it to the new columns itself, and counted as
    /// [`skipped`](ResealReport::skipped). A row whose bound column another write changed
    /// between the read and the write of one of its values keeps an envelope sealed to what
    /// was read: change a bound column and the row's encrypted values together, through the
    /// model, as at any other time.
    ///
    /// Code deployed before the model was `rebinding` keeps sealing to the columns before,
    /// without the mark, and cannot open what this run wrote. Run this once no such code is
    /// left; what it wrote meanwhile is found by [`rebind_pending`](Self::rebind_pending)
    /// and by the migrator, which counts the rows left when `rebinding` is removed and
    /// refuses while there is one.
    ///
    /// A value that opens under neither binding, or names a key the manager does not hold,
    /// is counted as [`failed`](ResealReport::failed) and left as it is.
    ///
    /// # Errors
    ///
    /// [`CqlError::ResealRefused`] when `M` is rebinding and the repository has no key
    /// manager; [`CqlError::LwtUnconfirmed`] when the store did not say whether a write
    /// applied; otherwise the store's error. The values written before an error stay written.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn rebind(&self, options: &ResealOptions) -> CqlResult<ResealReport> {
        let layout = match M::rebinding() {
            Some(id) => Layout::of::<M>(M::secret_columns().iter().copied())?.map(|l| (id, l)),
            None => None,
        };
        let Some((id, layout)) = layout else {
            let mut report = ResealReport::new();
            report.mark_complete();
            return Ok(report);
        };
        let hint = BindingHint::new(id);
        let keys = self.key_manager.as_deref();
        let keys = keys.ok_or_else(|| CqlError::ResealRefused {
            table: M::TABLE,
            column: layout.columns.first().map_or("", |column| column.name),
            reason: "the repository has no key manager",
        })?;
        self.rewrite_pages("rebind", &layout, options, |rows, report| {
            rewrites::<M>((keys, hint), &layout, rows, report)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Model;
    use fundamental_core::model::{BoundTo, CqlDb, CqlModel};
    use fundamental_db::ResealReport;
    use fundamental_encryption::{
        BindingHint, EncryptedString, KeyManager, RowBinding, RowParts, decode_envelope,
        encode_envelope,
    };

    use super::{is_pending, rebound};

    struct Account;
    impl Model for Account {
        const TYPE_NAME: &'static str = "Account";
    }
    impl BoundTo<CqlDb> for Account {}
    impl CqlModel for Account {
        const TABLE: &'static str = "accounts";
        type PartitionKey = String;
        type ClusteringKey = ();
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
    fn a_value_is_pending_while_it_is_an_envelope_without_the_mark() {
        let (keys, hint, parts) = (keys(), BindingHint::new(ID), parts());
        let envelope = sealed(&keys, &parts.0);
        assert!(is_pending(hint, &envelope));
        assert!(!is_pending(hint, &hint.mark(envelope)));
        assert!(!is_pending(hint, "plain text"), "no envelope, no binding");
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
