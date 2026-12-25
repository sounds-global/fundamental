//! Sealing a stored YCQL column in place, and unsealing one: the values a column in
//! transition (`#[model(sealing)]`, `#[model(unsealing)]`) still holds in its old form are
//! rewritten where they are.

use fundamental_core::Model;
use fundamental_core::model::{BoundTo, CqlDb, CqlModel, is_envelope};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{
    EncryptedString, KeyManager, RowBinding, RowParts, decode_envelope, encode_envelope,
};
use scylla::value::Row;
use tracing::{instrument, warn};

use super::CqlRepository;
use super::reseal::{Column, Layout, Rewrite, stored};
use crate::{CqlError, CqlResult, FromRow, ToRow};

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

    /// Whether `stored` is still to move: the test a read makes of it.
    fn is_pending(self, stored: &str) -> bool {
        match self {
            Self::Sealing => !is_envelope(stored),
            Self::Unsealing => is_envelope(stored),
        }
    }

    /// What a run in this direction is timed and logged as.
    const fn operation(self) -> &'static str {
        match self {
            Self::Sealing => "seal_stored",
            Self::Unsealing => "open_stored",
        }
    }

    /// What reads the columns of `M` in this transition, or `None` when it has none.
    fn layout<M: Model + CqlModel + ToRow>(self) -> CqlResult<Option<Layout>> {
        let declared = self.declared::<M>();
        let moving = M::secret_columns().iter();
        Layout::of::<M>(moving.filter(|(name, _)| declared.contains(name)).copied())
    }
}

/// Whether `row` holds a value still to move in `direction`.
fn is_pending(direction: Direction, columns: &[Column], row: &Row) -> bool {
    let mut values = columns.iter().filter_map(|column| stored(row, column));
    values.any(|value| direction.is_pending(value))
}

/// `old` in its new form for the row bound to `parts`: sealed under the column's key, or
/// opened. `None` when it has moved already, or was counted in `report` as left where it is.
fn moved<M: CqlModel>(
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

/// The values of a page that moved; the ones left where they are are counted in `report`.
fn rewrites<M>(
    direction: Direction,
    (keys, layout): (&KeyManager, &Layout),
    rows: &[Row],
    report: &mut ResealReport,
) -> CqlResult<Vec<Rewrite>>
where
    M: CqlModel + FromRow,
{
    let mut rewrites = Vec::new();
    for row in rows {
        if !is_pending(direction, &layout.columns, row) {
            continue;
        }
        let parts = M::row_bound_parts(&row.columns).ok();
        for column in &layout.columns {
            let Some(old) = stored(row, column) else {
                continue;
            };
            let new = moved::<M>(direction, (keys, column), old, parts.as_ref(), report);
            if let Some(new) = new {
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
    /// How many rows hold a plain value in a column that is being sealed in place
    /// (`#[model(sealing)]`). Zero means [`seal_stored`](Self::seal_stored) has nothing left
    /// to do, and `sealing` can be removed.
    ///
    /// YCQL matches no pattern, so this reads the whole table, a page at a time, and tells a
    /// plain value from an envelope here, as a read of the model does: every row crosses the
    /// wire. Nothing is decrypted, so it needs no key manager. Soft-deleted rows are counted.
    ///
    /// # Errors
    ///
    /// The store's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stored_plain(&self) -> CqlResult<u64> {
        self.pending_rows(Direction::Sealing).await
    }

    /// Seals every plain value a column being sealed in place (`#[model(sealing)]`) still
    /// holds, under the column's key and for its own row, and reports what it did.
    ///
    /// The run reads the whole table, [`batch_size`](ResealOptions::with_batch_size) rows a
    /// page, and a page is a batch. It can be stopped at any batch and run again: a later run
    /// reads the table from its start and finds only what is still plain, and one that finds
    /// nothing plain writes nothing. Soft-deleted rows are sealed too. Only the columns in
    /// transition are written, each value with the seconds the plain one still had to live.
    ///
    /// YCQL has no transaction over several rows, so a batch is not one: each value is one
    /// conditional write (`UPDATE … SET column = new WHERE key IF column = old`), applied or
    /// not on its own. That condition is what makes the run safe beside the application's
    /// writes: a value another write changed first no longer equals the plain one that was
    /// read, so it is left to that write, which sealed it itself, and counted as
    /// [`skipped`](ResealReport::skipped).
    ///
    /// Code deployed before the column was `sealing` still writes plain values, and takes an
    /// envelope it reads for the value. Run this once no such code is left; what it wrote
    /// meanwhile is found by [`stored_plain`](Self::stored_plain) and by the migrator, which
    /// counts the plain values left when `sealing` is removed and refuses while there is one.
    /// Nothing in YCQL refuses a plain value written after that.
    ///
    /// A stored plain value that itself starts as an envelope does cannot be told from one:
    /// it is left as it is, and refused when it is read. Write it again through the model.
    ///
    /// # Errors
    ///
    /// [`CqlError::ResealRefused`] when `M` has such a column and the repository no key
    /// manager; [`CqlError::LwtUnconfirmed`] when the store did not say whether a write
    /// applied; otherwise the store's error. The values written before an error stay written.
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn seal_stored(&self, options: &ResealOptions) -> CqlResult<ResealReport> {
        self.move_stored(Direction::Sealing, options).await
    }

    /// How many rows hold an envelope in a column that is being unsealed in place
    /// (`#[model(unsealing)]`). Zero means [`open_stored`](Self::open_stored) has nothing
    /// left to do, and `unsealing` can be removed. It reads the whole table, as
    /// [`stored_plain`](Self::stored_plain) does, and needs no key manager.
    ///
    /// # Errors
    ///
    /// The store's error.
    #[instrument(level = "debug", skip(self), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn stored_sealed(&self) -> CqlResult<u64> {
        self.pending_rows(Direction::Unsealing).await
    }

    /// Opens every envelope a column being unsealed in place (`#[model(unsealing)]`) still
    /// holds and stores the plain value in its place, as [`seal_stored`](Self::seal_stored)
    /// seals: in batches, resumable, and beside the application's own writes.
    ///
    /// An envelope under a key the manager does not hold, or that does not open for its
    /// row, is counted as [`failed`](ResealReport::failed) and left as it is; the migrator
    /// refuses to end the transition while one remains.
    ///
    /// # Errors
    ///
    /// As [`seal_stored`](Self::seal_stored).
    #[instrument(level = "debug", skip(self, options), fields(table = M::TABLE, model = M::TYPE_NAME), err(Debug))]
    pub async fn open_stored(&self, options: &ResealOptions) -> CqlResult<ResealReport> {
        self.move_stored(Direction::Unsealing, options).await
    }

    /// How many rows hold a value still to move in `direction`.
    async fn pending_rows(&self, direction: Direction) -> CqlResult<u64> {
        let Some(layout) = direction.layout::<M>()? else {
            return Ok(0);
        };
        let pending = |row: &Row| is_pending(direction, &layout.columns, row);
        self.count_rows(direction.operation(), &layout, pending)
            .await
    }

    /// Moves every value still to move in `direction`, a batch at a time.
    async fn move_stored(
        &self,
        direction: Direction,
        options: &ResealOptions,
    ) -> CqlResult<ResealReport> {
        let Some(layout) = direction.layout::<M>()? else {
            let mut report = ResealReport::new();
            report.mark_complete();
            return Ok(report);
        };
        let keys = self.key_manager.as_deref();
        let keys = keys.ok_or_else(|| CqlError::ResealRefused {
            table: M::TABLE,
            column: layout.columns.first().map_or("", |column| column.name),
            reason: "the repository has no key manager",
        })?;
        self.rewrite_pages(direction.operation(), &layout, options, |rows, report| {
            rewrites::<M>(direction, (keys, &layout), rows, report)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use fundamental_db::ResealReport;
    use fundamental_encryption::{KeyManager, RowBinding, RowParts, encode_envelope};

    use fundamental_core::Model;
    use fundamental_core::model::{BoundTo, CqlDb, CqlModel};

    use super::{Column, Direction, moved};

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

    fn keys() -> KeyManager {
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        keys.build().expect("keys")
    }

    fn token() -> Column {
        Column {
            name: "api_token",
            key_id: "pii",
            at: 1,
            ttl_at: 2,
        }
    }

    fn parts() -> RowParts {
        vec![("id", Some(b"7".to_vec()))]
    }

    fn sealed(keys: &KeyManager, parts: &RowParts) -> String {
        let row = RowBinding::new("accounts", "api_token", parts);
        encode_envelope(&keys.encrypt_string("tok-7", "pii", &row).expect("sealed"))
    }

    #[test]
    fn a_value_is_still_to_move_exactly_when_a_read_takes_it_for_the_old_form() {
        let envelope = sealed(&keys(), &parts());
        assert!(Direction::Sealing.is_pending("tok-7"));
        assert!(!Direction::Sealing.is_pending(&envelope));
        assert!(Direction::Unsealing.is_pending(&envelope));
        assert!(!Direction::Unsealing.is_pending("tok-7"));
        assert!(Direction::Sealing.is_pending(r#"{"key_id":"pii"}"#));
    }

    #[test]
    fn a_plain_value_is_sealed_for_its_row_and_an_envelope_is_opened() {
        let (keys, parts, column) = (keys(), parts(), token());
        let mut report = ResealReport::new();
        let with = (&keys, &column);

        let envelope =
            moved::<Account>(Direction::Sealing, with, "tok-7", Some(&parts), &mut report);
        let envelope = envelope.expect("sealed");
        assert!(Direction::Unsealing.is_pending(&envelope), "{envelope}");
        let opened = moved::<Account>(
            Direction::Unsealing,
            with,
            &envelope,
            Some(&parts),
            &mut report,
        );
        assert_eq!(opened.as_deref(), Some("tok-7"));
        assert_eq!(report.failed(), 0);
    }

    #[test]
    fn a_value_already_moved_is_left_and_one_that_cannot_move_is_counted() {
        let (keys, parts, column) = (keys(), parts(), token());
        let mut report = ResealReport::new();
        let with = (&keys, &column);
        let envelope = sealed(&keys, &parts);

        assert_eq!(
            moved::<Account>(
                Direction::Sealing,
                with,
                &envelope,
                Some(&parts),
                &mut report
            ),
            None
        );
        assert_eq!(report.failed(), 0, "already an envelope");

        let other: RowParts = vec![("id", Some(b"8".to_vec()))];
        assert_eq!(
            moved::<Account>(
                Direction::Unsealing,
                with,
                &envelope,
                Some(&other),
                &mut report
            ),
            None
        );
        assert_eq!(
            moved::<Account>(Direction::Sealing, with, "tok-7", None, &mut report),
            None
        );
        assert_eq!(report.failed(), 2);
    }
}
