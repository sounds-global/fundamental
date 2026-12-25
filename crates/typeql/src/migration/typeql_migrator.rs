//! [`TypeqlMigrator`]: applies migration files, each once, recording them in the database.

use std::time::{Duration, Instant};

use chrono::Utc;
use fundamental_core::model::typeql::{SealedField, Value};
use tokio::time::sleep;
use tracing::{debug, info, instrument, warn};

use super::envelope_guard::EnvelopeGuard;
use super::{AppliedMigration, MigrationFile, TypeqlMigrationError};
use crate::{Query, Row, TransactionKind, TypeqlError, TypeqlPool, TypeqlTransaction};

/// The ledger: one `fundamental-migration` entity per applied migration, keyed by its name.
/// `define` changes nothing that is already declared the same way, so it runs in every
/// migration's transaction.
const LEDGER: &str = "define \
    attribute fundamental-migration-name, value string; \
    attribute fundamental-migration-checksum, value string; \
    attribute fundamental-migration-applied-at, value datetime-tz; \
    entity fundamental-migration, \
        owns fundamental-migration-name @key, \
        owns fundamental-migration-checksum @card(1..1), \
        owns fundamental-migration-applied-at @card(1..1);";

/// What tells a schema text that holds the ledger from one that does not.
const LEDGER_MARK: &str = "fundamental-migration-name";

const APPLIED: &str = "match $m isa fundamental-migration, \
    has fundamental-migration-name $name, \
    has fundamental-migration-checksum $checksum, \
    has fundamental-migration-applied-at $at; \
    select $name, $checksum, $at;";

const APPLIED_ONE: &str = "match $m isa fundamental-migration, \
    has fundamental-migration-name == $name, \
    has fundamental-migration-checksum $checksum; \
    select $checksum;";

const RECORD: &str = "insert $m isa fundamental-migration, \
    has fundamental-migration-name == $name, \
    has fundamental-migration-checksum == $checksum, \
    has fundamental-migration-applied-at == $at;";

/// The first wait for a held schema lock; each later one doubles, up to [`LONGEST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_millis(100);
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// Applies migration files to one database.
///
/// Each file runs in a schema transaction of its own, together with the ledger row that
/// records it: either both are committed or neither is. A statement the server refuses, or a
/// commit it refuses for the data stored, leaves the schema and the ledger as they were.
///
/// # A field converted in place
///
/// The last migration of a field that was encrypted where it is stored gives its attribute
/// type the marker of an encrypted field, which the server refuses while a value is still
/// plain text: that is [`TypeqlMigrationError::StillPlain`]. The last migration of one that
/// was decrypted takes a marker away, which the server checks against nothing, so the
/// generator writes a read query before it that counts the envelopes left, and this migrator
/// refuses the file when it counts any: [`TypeqlMigrationError::StillSealed`]. No write
/// transaction commits while the schema transaction is open, so nothing slips in between the
/// count and the statement after it.
///
/// # Several instances at once
///
/// TypeDB gives one schema transaction at a time the database's schema lock, which is the
/// lease: an instance that finds it held waits, up to [`lock_wait`](Self::lock_wait). Under
/// the lock it reads the ledger again, so a migration another instance committed in the
/// meantime is skipped, and the ledger's `@key` on the name refuses a second row whatever
/// else happens. Every migration is applied exactly once.
///
/// When nothing is pending no schema transaction is opened: starting an up-to-date
/// application takes one read.
///
/// ```no_run
/// # use fundamental_typeql::migration::{MigrationFile, TypeqlMigrationError, TypeqlMigrator};
/// # async fn example(pool: fundamental_typeql::TypeqlPool) -> Result<(), TypeqlMigrationError> {
/// let files = [MigrationFile::new("0001_init", "define entity person;")?];
/// let applied = TypeqlMigrator::new(pool).apply_all(&files).await?;
/// assert_eq!(applied, ["0001_init"]);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
#[must_use]
pub struct TypeqlMigrator {
    pool: TypeqlPool,
    lock_wait: Duration,
}

impl TypeqlMigrator {
    /// A migrator on `pool`'s database that waits up to ten minutes for the schema lock.
    pub const fn new(pool: TypeqlPool) -> Self {
        Self {
            pool,
            lock_wait: Duration::from_secs(600),
        }
    }

    /// How long to wait for the schema lock another transaction holds before giving up with
    /// [`TypeqlMigrationError::LockHeld`].
    pub const fn lock_wait(mut self, wait: Duration) -> Self {
        self.lock_wait = wait;
        self
    }

    /// The migrations the database ran, in name order. None when it has no ledger yet.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::Database`] when the database cannot be read.
    #[instrument(level = "debug", skip(self), err(level = "debug", Debug))]
    pub async fn applied(&self) -> Result<Vec<AppliedMigration>, TypeqlMigrationError> {
        if !self.pool.schema().await?.contains(LEDGER_MARK) {
            debug!("the database has no migration ledger yet");
            return Ok(Vec::new());
        }
        let rows = self
            .pool
            .read(async |tx| tx.query(&Query::new(APPLIED)).await)
            .await?
            .into_rows();
        let mut applied = rows
            .iter()
            .map(applied_of)
            .collect::<Result<Vec<_>, TypeqlError>>()?;
        applied.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(applied)
    }

    /// Applies every file of `files` the database has not run, in the order given, and
    /// answers the names of those this call applied.
    ///
    /// Before anything runs, every file the ledger already holds is compared with its
    /// recorded checksum.
    ///
    /// # Errors
    /// - [`TypeqlMigrationError::MigrationChanged`]: an applied file was edited. Nothing ran.
    /// - [`TypeqlMigrationError::MigrationFailed`]: a statement or the commit was refused.
    ///   That migration left nothing behind; the ones before it stay applied.
    /// - [`TypeqlMigrationError::StillPlain`], [`TypeqlMigrationError::StillSealed`]: a field
    ///   converted in place still holds values that were not converted. Nothing of that
    ///   migration was applied.
    /// - [`TypeqlMigrationError::LockHeld`]: the schema lock stayed held.
    /// - [`TypeqlMigrationError::Database`]: the ledger could not be read.
    #[instrument(level = "info", skip_all, fields(files = files.len()), err(Debug))]
    pub async fn apply_all(
        &self,
        files: &[MigrationFile],
    ) -> Result<Vec<String>, TypeqlMigrationError> {
        let applied = self.applied().await?;
        for record in &applied {
            match files.iter().find(|file| file.name() == record.name) {
                Some(file) => unchanged(file, &record.checksum)?,
                None => warn!(
                    name = %record.name,
                    "the database ran a migration that is not among the files"
                ),
            }
        }
        let mut ran = Vec::new();
        for file in files {
            if applied.iter().any(|record| record.name == file.name()) {
                continue;
            }
            if self.apply_one(file).await? {
                ran.push(file.name().to_owned());
            }
        }
        info!(applied = ran.len(), "TypeDB migrations are up to date");
        Ok(ran)
    }

    /// Applies `file` unless another instance did meanwhile; says whether this call did.
    #[instrument(level = "info", skip_all, fields(name = file.name(), checksum = file.checksum()))]
    async fn apply_one(&self, file: &MigrationFile) -> Result<bool, TypeqlMigrationError> {
        let tx = self.schema_transaction().await?;
        let outcome = run(&tx, file).await;
        match outcome {
            Ok(true) => {
                let total = file.statements().len();
                tx.commit()
                    .await
                    .map_err(|cause| failed(file, total, cause))?;
                info!("migration applied");
                Ok(true)
            }
            Ok(false) => {
                info!("another instance applied the migration first; skipped");
                discard(tx).await;
                Ok(false)
            }
            Err(error) => {
                discard(tx).await;
                Err(error)
            }
        }
    }

    /// A schema transaction, waited for while another holds the schema lock.
    async fn schema_transaction(&self) -> Result<TypeqlTransaction, TypeqlMigrationError> {
        let started = Instant::now();
        let mut wait = FIRST_WAIT;
        loop {
            let cause = match self.pool.begin(TransactionKind::Schema).await {
                Ok(tx) => return Ok(tx),
                Err(error @ TypeqlError::SchemaLocked { .. }) => error,
                Err(error) => return Err(error.into()),
            };
            let waited = started.elapsed();
            if waited >= self.lock_wait {
                return Err(TypeqlMigrationError::LockHeld {
                    waited_ms: millis(waited),
                    cause: Box::new(cause),
                });
            }
            debug!(
                waited_ms = millis(waited),
                next_ms = millis(wait),
                "the schema lock is held; waiting"
            );
            sleep(wait).await;
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

async fn discard(tx: TypeqlTransaction) {
    if let Err(error) = tx.rollback().await {
        warn!(?error, "rolling a migration's transaction back failed");
    }
}

/// `file` refused at its statement `index`, counted from zero.
fn failed(file: &MigrationFile, index: usize, cause: TypeqlError) -> TypeqlMigrationError {
    let name = file.name().to_owned();
    let (step, total) = (index + 1, file.statements().len());
    let statement = file.statements().get(index);
    let cause = Box::new(cause);
    // The marker of an encrypted field, refused for a stored value that is no envelope.
    let still_plain = cause.server_code() == Some("CNT6")
        && statement.is_some_and(|statement| statement.contains(&SealedField::MARKER.to_string()));
    let statement = statement.map_or_else(|| "commit".to_owned(), Clone::clone);
    if still_plain {
        return TypeqlMigrationError::StillPlain {
            name,
            step,
            total,
            statement,
            cause,
        };
    }
    TypeqlMigrationError::MigrationFailed {
        name,
        step,
        total,
        statement,
        cause,
    }
}

/// Refuses `file` at its statement `index` when that statement is the guard of a field
/// decrypted in place and `rows`, its answer, count an envelope still stored.
fn refuse_still_sealed(
    file: &MigrationFile,
    index: usize,
    statement: &str,
    rows: &[Row],
) -> Result<(), TypeqlMigrationError> {
    let Some(guard) = EnvelopeGuard::read(statement) else {
        return Ok(());
    };
    let count = EnvelopeGuard::counted(rows).ok_or(TypeqlError::UnexpectedAnswer {
        expected: "one row holding the count of the envelopes still stored",
    })?;
    if count == 0 {
        debug!(attribute = guard.label(), "no value is still an envelope");
        return Ok(());
    }
    Err(TypeqlMigrationError::StillSealed {
        name: file.name().to_owned(),
        step: index + 1,
        total: file.statements().len(),
        attribute: guard.label().to_owned(),
        count,
    })
}

/// Whether `file` is still what was applied under `checksum`.
fn unchanged(file: &MigrationFile, checksum: &str) -> Result<(), TypeqlMigrationError> {
    if file.checksum() == checksum {
        return Ok(());
    }
    Err(TypeqlMigrationError::MigrationChanged {
        name: file.name().to_owned(),
        applied: checksum.to_owned(),
        found: file.checksum().to_owned(),
    })
}

/// Runs `file` and records it, inside `tx`. `false` when the ledger already holds it.
async fn run(tx: &TypeqlTransaction, file: &MigrationFile) -> Result<bool, TypeqlMigrationError> {
    tx.query(&Query::new(LEDGER)).await?;
    let name = || Value::String(file.name().to_owned());
    let held = tx
        .query(&Query::new(APPLIED_ONE).bind("name", name()))
        .await?
        .into_rows();
    if let Some(row) = held.first() {
        unchanged(file, &text_of(row, "checksum")?)?;
        return Ok(false);
    }
    for (index, statement) in file.statements().iter().enumerate() {
        debug!(step = index + 1, statement, "running a migration statement");
        let answer = tx
            .query(&Query::new(statement.as_str()))
            .await
            .map_err(|cause| failed(file, index, cause))?;
        refuse_still_sealed(file, index, statement, &answer.into_rows())?;
    }
    let record = Query::new(RECORD)
        .bind("name", name())
        .bind("checksum", Value::String(file.checksum().to_owned()))
        .bind("at", Value::DatetimeTz(Utc::now().fixed_offset()));
    tx.query(&record).await?;
    Ok(true)
}

fn unexpected() -> TypeqlError {
    TypeqlError::UnexpectedAnswer {
        expected: "a migration ledger row",
    }
}

fn text_of(row: &Row, variable: &str) -> Result<String, TypeqlError> {
    match row.get(variable).and_then(|concept| concept.value()) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(unexpected()),
    }
}

fn applied_of(row: &Row) -> Result<AppliedMigration, TypeqlError> {
    let Some(Value::DatetimeTz(applied_at)) = row.get("at").and_then(|concept| concept.value())
    else {
        return Err(unexpected());
    };
    Ok(AppliedMigration {
        name: text_of(row, "name")?,
        checksum: text_of(row, "checksum")?,
        applied_at: *applied_at,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use fundamental_core::Error as _;

    use super::*;
    use crate::{Answer, Backend, BackendTransaction, BeginOptions, Concept, TypeqlResult};

    /// A database whose ledger holds `applied`, and whose schema lock is `locked`.
    #[derive(Default)]
    struct Ledgered {
        applied: Vec<(&'static str, String)>,
        locked: bool,
        begun: Arc<Mutex<Vec<TransactionKind>>>,
    }

    struct Reading(Vec<Row>);

    #[async_trait]
    impl Backend for Ledgered {
        async fn begin(
            &self,
            kind: TransactionKind,
            _options: &BeginOptions,
        ) -> TypeqlResult<Box<dyn BackendTransaction>> {
            self.begun.lock().expect("begun").push(kind);
            if kind == TransactionKind::Schema && self.locked {
                return Err(TypeqlError::from_server_codes(["TXN2"], "schema lock"));
            }
            let attribute = |label: &str, value: Value| Concept::Attribute {
                label: label.to_owned(),
                value,
            };
            let rows = self
                .applied
                .iter()
                .map(|(name, checksum)| {
                    Row::new(vec![
                        (
                            "name".to_owned(),
                            attribute("n", Value::String((*name).to_owned())),
                        ),
                        (
                            "checksum".to_owned(),
                            attribute("c", Value::String(checksum.clone())),
                        ),
                        (
                            "at".to_owned(),
                            attribute("a", Value::DatetimeTz(Utc::now().fixed_offset())),
                        ),
                    ])
                })
                .collect();
            Ok(Box::new(Reading(rows)))
        }

        async fn ping(&self) -> TypeqlResult<()> {
            Ok(())
        }

        async fn schema(&self) -> TypeqlResult<String> {
            Ok(if self.applied.is_empty() {
                String::new()
            } else {
                LEDGER.to_owned()
            })
        }
    }

    #[async_trait]
    impl BackendTransaction for Reading {
        async fn query(&mut self, _query: &Query) -> TypeqlResult<Answer> {
            Ok(Answer::Rows(self.0.clone()))
        }

        async fn commit(self: Box<Self>) -> TypeqlResult<()> {
            Ok(())
        }

        async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
            Ok(())
        }
    }

    fn file(text: &str) -> MigrationFile {
        MigrationFile::new("0001_init", text).expect("a migration")
    }

    #[tokio::test]
    async fn a_database_with_no_ledger_has_applied_nothing() {
        let migrator = TypeqlMigrator::new(TypeqlPool::from_backend(Ledgered::default()));
        assert!(migrator.applied().await.expect("read").is_empty());
    }

    #[tokio::test]
    async fn nothing_pending_opens_no_schema_transaction() {
        let init = file("define entity person;");
        let backend = Ledgered {
            applied: vec![("0001_init", init.checksum().to_owned())],
            ..Ledgered::default()
        };
        let begun = Arc::clone(&backend.begun);
        let migrator = TypeqlMigrator::new(TypeqlPool::from_backend(backend));

        let ran = migrator.apply_all(&[init]).await.expect("up to date");

        assert!(ran.is_empty());
        assert_eq!(*begun.lock().expect("begun"), [TransactionKind::Read]);
    }

    #[tokio::test]
    async fn an_applied_file_that_was_edited_is_refused_before_anything_runs() {
        let backend = Ledgered {
            applied: vec![(
                "0001_init",
                file("define entity person;").checksum().to_owned(),
            )],
            ..Ledgered::default()
        };
        let begun = Arc::clone(&backend.begun);
        let migrator = TypeqlMigrator::new(TypeqlPool::from_backend(backend));

        let refused = migrator
            .apply_all(&[file("define entity human;")])
            .await
            .expect_err("refused");

        assert!(
            matches!(&refused, TypeqlMigrationError::MigrationChanged { name, .. } if name == "0001_init"),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "TYPEQL_MIG_009");
        assert_eq!(refused.http_status_code(), 409);
        assert_eq!(*begun.lock().expect("begun"), [TransactionKind::Read]);
    }

    #[tokio::test]
    async fn a_schema_lock_that_stays_held_is_given_up_on_as_retryable() {
        let backend = Ledgered {
            locked: true,
            ..Ledgered::default()
        };
        let migrator = TypeqlMigrator::new(TypeqlPool::from_backend(backend))
            .lock_wait(Duration::from_millis(1));

        let refused = migrator
            .apply_all(&[file("define entity person;")])
            .await
            .expect_err("locked");

        assert!(
            matches!(refused, TypeqlMigrationError::LockHeld { .. }),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "TYPEQL_MIG_011");
        assert!(refused.is_retryable());
    }
}
