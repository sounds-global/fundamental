//! [`ResealModels`]: the models of a migrate binary that hold encrypted fields, and the two
//! commands that run over them.

use fundamental_core::AnyError;
#[cfg(any(feature = "sql", feature = "cql"))]
use fundamental_core::model::{BoundTo, Model};
#[cfg(feature = "cql")]
use fundamental_core::model::{CqlDb, CqlModel};
#[cfg(feature = "sql")]
use fundamental_core::model::{SqlDb, SqlModel};
#[cfg(feature = "cql")]
use fundamental_cql::CqlPool;
use fundamental_db::ResealReport;
use fundamental_db::migration::{MigrationError, MigrationResult};
use fundamental_encryption::SharedKeyManager;
#[cfg(feature = "sql")]
use fundamental_sql::SqlPool;
#[cfg(feature = "typeql")]
use fundamental_typeql::TypeqlPool;
#[cfg(feature = "typeql")]
use fundamental_typeql::migration::TypeqlSchema;
use tracing::{debug, info, warn};

use super::keys_args::named;
#[cfg(feature = "cql")]
use super::resealable::CqlSealed;
#[cfg(feature = "sql")]
use super::resealable::SqlSealed;
#[cfg(feature = "typeql")]
use super::resealable::TypeqlSealed;
use super::resealable::{Resealable, Sealing};
use super::{KeysArgs, KeysCommandError, ResealEngine};

/// What a model with encrypted columns and no repository is answered with.
const UNREADABLE: &str = "cannot be resealed: it has encrypted columns but no row conversion \
                          (`FromRow` and `ToRow`), so no repository reads it";

/// Which of the two commands runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Stale,
    Reseal,
}

/// One model with an encrypted field.
struct Entry {
    engine: ResealEngine,
    /// The table, or the TypeDB label.
    store: String,
    /// The Rust type, without its path.
    type_name: &'static str,
    /// `None` for a model no repository reads: it is reported, and is never clean.
    model: Option<Box<dyn Resealable>>,
}

impl Entry {
    fn shown(&self) -> String {
        format!("{} {} ({})", self.engine, self.store, self.type_name)
    }
}

/// The registry behind a migrate binary's `stale` and `reseal`: every registered model that
/// holds an encrypted field, each behind its own repository, with the app's key manager.
///
/// `migrate_main!` builds it from what the binary already lists: the models of
/// `sql = (<conn>, [...])` and `cql = (<conn>, [...])`, and the entities and relations of the
/// `typeql` schema ([`TypeqlSchema::sealed_models`]). A model with no encrypted field is left
/// out. One written by hand does the same:
///
/// ```no_run
/// # use fundamental_db::migration::MigrationError;
/// # use fundamental_db_migrator::{KeysArgs, ResealModels};
/// # use fundamental_encryption::SharedKeyManager;
/// # use fundamental_typeql::TypeqlPool;
/// # use fundamental_typeql::migration::TypeqlSchema;
/// # async fn run(
/// #     keys: SharedKeyManager,
/// #     pool: TypeqlPool,
/// #     schema: TypeqlSchema,
/// # ) -> Result<(), MigrationError> {
/// let mut models = ResealModels::reseal(KeysArgs::default(), keys);
/// models.typeql(&pool, &schema);
/// // One line per model, then the total; an error when a key cannot be retired yet.
/// models.run(&mut |line| println!("{line}")).await?;
/// # Ok(())
/// # }
/// ```
///
/// # What is not covered
///
/// An on-device (`offline`) store, whose rows are sealed with keys this binary never holds;
/// the tables of an `embedded` set, which arrive as schemas and not as models; and a TypeDB
/// type registered by hand, which has no Rust model.
pub struct ResealModels {
    action: Action,
    args: KeysArgs,
    keys: SharedKeyManager,
    #[cfg(feature = "sql")]
    sql: Option<SqlPool>,
    #[cfg(feature = "cql")]
    cql: Option<CqlPool>,
    /// The engines the binary has, among those `--engine` leaves in.
    engines: Vec<ResealEngine>,
    entries: Vec<Entry>,
}

impl ResealModels {
    /// A registry for `stale`: it counts, and writes nothing.
    #[must_use]
    pub fn stale(args: KeysArgs, keys: SharedKeyManager) -> Self {
        Self::new(Action::Stale, args, keys)
    }

    /// A registry for `reseal`.
    #[must_use]
    pub fn reseal(args: KeysArgs, keys: SharedKeyManager) -> Self {
        Self::new(Action::Reseal, args, keys)
    }

    fn new(action: Action, args: KeysArgs, keys: SharedKeyManager) -> Self {
        Self {
            action,
            args,
            keys,
            #[cfg(feature = "sql")]
            sql: None,
            #[cfg(feature = "cql")]
            cql: None,
            engines: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// Whether `engine` is covered, so that a binary connects only to the stores it will read:
    /// `--engine` named it, or named none.
    #[must_use]
    pub fn wants(&self, engine: ResealEngine) -> bool {
        self.args.wants(engine)
    }

    /// Gives the YSQL pool the models registered after it are read through, with this
    /// registry's key manager in place of any the pool had.
    #[cfg(feature = "sql")]
    pub fn sql(&mut self, pool: &SqlPool) {
        self.sql = Some(pool.clone().with_key_manager(self.keys.clone()));
        self.engines.push(ResealEngine::Sql);
    }

    /// Gives the YCQL pool the models registered after it are read through, with this
    /// registry's key manager in place of any the pool had.
    #[cfg(feature = "cql")]
    pub fn cql(&mut self, pool: &CqlPool) {
        self.cql = Some(pool.clone().with_key_manager(self.keys.clone()));
        self.engines.push(ResealEngine::Cql);
    }

    /// Registers every entity and relation of `schema` that holds an encrypted field, read
    /// through `pool` with this registry's key manager.
    ///
    /// Each is read as its repository reads it: the instances of exactly its type. A subtype
    /// is a model of its own in `schema`, so its instances, with the fields they inherit, are
    /// resealed once, through it, and no stored value is read twice.
    #[cfg(feature = "typeql")]
    pub fn typeql(&mut self, pool: &TypeqlPool, schema: &TypeqlSchema) {
        let pool = pool.clone().with_key_manager(self.keys.clone());
        self.engines.push(ResealEngine::Typeql);
        for model in schema.sealed_models() {
            self.entries.push(Entry {
                engine: ResealEngine::Typeql,
                store: model.label().to_owned(),
                type_name: model.type_name(),
                model: Some(Box::new(TypeqlSealed {
                    pool: pool.clone(),
                    model: *model,
                })),
            });
        }
    }

    /// Registers the YSQL model `M`, read through the pool [`sql`](Self::sql) was given; a
    /// model with no `Secret` column is left out.
    #[cfg(feature = "sql")]
    pub fn sql_model<M>(&mut self)
    where
        M: BoundTo<SqlDb>
            + SqlModel
            + Model
            + fundamental_sql::FromRow
            + fundamental_sql::ToRow
            + Send
            + Sync
            + 'static,
    {
        let Some(pool) = self.sql.as_ref().filter(|_| sealed::<M>()) else {
            return;
        };
        let model = SqlSealed(pool.repository::<M>());
        self.add(ResealEngine::Sql, M::TABLE, M::TYPE_NAME, Box::new(model));
    }

    /// Registers the YCQL model `M`, read through the pool [`cql`](Self::cql) was given; a
    /// model with no `Secret` column is left out.
    #[cfg(feature = "cql")]
    pub fn cql_model<M>(&mut self)
    where
        M: BoundTo<CqlDb>
            + CqlModel
            + Model
            + fundamental_cql::ToRow
            + fundamental_cql::FromRow
            + Send
            + Sync
            + 'static,
    {
        let Some(pool) = self.cql.as_ref().filter(|_| sealed::<M>()) else {
            return;
        };
        let model = CqlSealed(pool.repository::<M>());
        self.add(ResealEngine::Cql, M::TABLE, M::TYPE_NAME, Box::new(model));
    }

    #[cfg(any(feature = "sql", feature = "cql"))]
    fn add(
        &mut self,
        engine: ResealEngine,
        store: &str,
        type_name: &'static str,
        model: Box<dyn Resealable>,
    ) {
        self.entries.push(Entry {
            engine,
            store: store.to_owned(),
            type_name,
            model: Some(model),
        });
    }

    /// Lists a model of `engine` that has encrypted columns and no repository to read them:
    /// both commands report it, and neither is clean while it is there.
    pub(crate) fn unreadable(
        &mut self,
        engine: ResealEngine,
        store: &str,
        type_name: &'static str,
    ) {
        self.entries.push(Entry {
            engine,
            store: store.to_owned(),
            type_name,
            model: None,
        });
    }

    /// Runs the command over every model `--model` and `--engine` leave in, handing `say` one
    /// line per model as each finishes, then the total.
    ///
    /// # Errors
    /// [`KeysCommandError::Stale`] when `stale` counted a stale value, and
    /// [`KeysCommandError::NotClean`] when a model's reseal was not
    /// [clean](ResealReport::is_clean): the lines were said first.
    /// [`KeysCommandError::EngineAbsent`] and [`KeysCommandError::UnknownModel`] for a flag
    /// that names nothing, before anything is read. Otherwise the store's own error, with its
    /// code; what was resealed before it stays resealed.
    pub fn run<'a>(&'a self, say: &'a mut dyn FnMut(&str)) -> Sealing<'a, ()> {
        Box::pin(async move {
            let chosen = self.chosen()?;
            if chosen.is_empty() {
                say("no model holds an encrypted field: nothing to reseal");
                return Ok(());
            }
            let mut total = Total::default();
            for entry in &chosen {
                let line = self.one(entry, &mut total).await?;
                say(&format!("{}: {line}", entry.shown()));
            }
            say(&total.line(self.action, chosen.len()));
            self.verdict(&total)
        })
    }

    /// The entries the flags leave in.
    fn chosen(&self) -> MigrationResult<Vec<&Entry>> {
        if let Some(engine) = self.args.engine().filter(|e| !self.engines.contains(e)) {
            return Err(refusal(KeysCommandError::EngineAbsent {
                engine: engine.word().to_owned(),
            }));
        }
        let unknown: Vec<&str> = self
            .args
            .models()
            .iter()
            .filter(|name| !self.entries.iter().any(|entry| entry.is(name)))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            let known: Vec<String> = self.entries.iter().map(Entry::shown).collect();
            return Err(refusal(KeysCommandError::UnknownModel {
                names: unknown.join(", "),
                known: if known.is_empty() {
                    "none".to_owned()
                } else {
                    known.join(", ")
                },
            }));
        }
        Ok(self
            .entries
            .iter()
            .filter(|entry| self.args.wants(entry.engine))
            .filter(|entry| self.args.names(&entry.store, entry.type_name))
            .collect())
    }

    /// Runs the command on one model, and gives its line.
    async fn one(&self, entry: &Entry, total: &mut Total) -> MigrationResult<String> {
        let Some(model) = &entry.model else {
            return Ok(total.unreadable(entry));
        };
        match self.action {
            Action::Stale => Ok(total.stale_of(entry, model.stale().await?)),
            Action::Reseal => {
                let report = model.reseal(&self.args.options()).await?;
                Ok(total.resealed(entry, &report))
            }
        }
    }

    /// Whether every model was clean, as the error the exit status is read from.
    fn verdict(&self, total: &Total) -> MigrationResult<()> {
        match (total.unclean, self.action) {
            (0, _) => Ok(()),
            (models, Action::Stale) => Err(refusal(KeysCommandError::Stale { models })),
            (models, Action::Reseal) => Err(refusal(KeysCommandError::NotClean { models })),
        }
    }
}

impl Entry {
    fn is(&self, name: &str) -> bool {
        named(name, &self.store, self.type_name)
    }
}

/// What the models of one run add up to.
#[derive(Debug, Default)]
struct Total {
    stale: u64,
    rewritten: u64,
    skipped: u64,
    failed: u64,
    /// The models that are not clean.
    unclean: usize,
}

impl Total {
    /// Counts a model no repository reads, and gives its line.
    fn unreadable(&mut self, entry: &Entry) -> String {
        warn!(engine = %entry.engine, model = entry.store, "a model with encrypted columns has no repository");
        self.unclean += 1;
        UNREADABLE.to_owned()
    }

    /// Counts what `stale` found in one model, and gives its line.
    fn stale_of(&mut self, entry: &Entry, stale: u64) -> String {
        debug!(engine = %entry.engine, model = entry.store, stale, "stale counted");
        self.stale += stale;
        self.unclean += usize::from(stale > 0);
        format!("{stale} stale {}", entry.engine.unit())
    }

    /// Counts one model's reseal, and gives its line.
    fn resealed(&mut self, entry: &Entry, report: &ResealReport) -> String {
        info!(
            engine = %entry.engine,
            model = entry.store,
            rewritten = report.rewritten(),
            skipped = report.skipped(),
            failed = report.failed(),
            complete = report.complete(),
            "model resealed"
        );
        self.count(report);
        reseal_line(report)
    }

    fn count(&mut self, report: &ResealReport) {
        self.rewritten += report.rewritten();
        self.skipped += report.skipped();
        self.failed += report.failed();
        self.unclean += usize::from(!report.is_clean());
    }

    fn line(&self, action: Action, models: usize) -> String {
        match action {
            Action::Stale => format!(
                "total: {} stale in {} of {models} model(s)",
                self.stale, self.unclean
            ),
            Action::Reseal => format!(
                "total: {} rewritten, {} skipped, {} failed in {models} model(s), {} not clean",
                self.rewritten, self.skipped, self.failed, self.unclean
            ),
        }
    }
}

/// One model's reseal, as its line says it: the counts, each key that is not held with the
/// values that name it, the values that did not open, and whether the run was cut short.
fn reseal_line(report: &ResealReport) -> String {
    let mut line = format!(
        "{} rewritten, {} skipped, {} failed",
        report.rewritten(),
        report.skipped(),
        report.failed()
    );
    if !report.not_held().is_empty() {
        let keys: Vec<String> = report
            .not_held()
            .iter()
            .map(|((key_id, version), values)| format!("{key_id} v{version} ({values})"))
            .collect();
        line.push_str(&format!("; not held: {}", keys.join(", ")));
    }
    if report.refused() > 0 {
        line.push_str(&format!("; {} did not open", report.refused()));
    }
    if !report.complete() {
        line.push_str("; stopped by --max-batches");
    }
    line
}

/// Whether `M` has a `Secret` column.
#[cfg(any(feature = "sql", feature = "cql"))]
fn sealed<M: Model>() -> bool {
    !M::secret_columns().is_empty()
}

fn refusal(error: KeysCommandError) -> MigrationError {
    AnyError::new(error).into()
}

#[cfg(test)]
mod tests {
    use fundamental_db::ResealReport;

    use super::{Action, Total, reseal_line};

    #[test]
    fn a_clean_reseal_is_its_three_counts() {
        let mut report = ResealReport::new();
        report.record_rewritten(12);
        report.record_skipped(1);
        report.mark_complete();
        assert_eq!(reseal_line(&report), "12 rewritten, 1 skipped, 0 failed");
    }

    #[test]
    fn a_reseal_names_each_key_not_held_what_did_not_open_and_a_run_cut_short() {
        let mut report = ResealReport::new();
        report.record_rewritten(4);
        report.record_not_held("pii", 1);
        report.record_not_held("pii", 1);
        report.record_not_held("records", 3);
        report.record_refused();
        assert_eq!(
            reseal_line(&report),
            "4 rewritten, 0 skipped, 4 failed; not held: pii v1 (2), records v3 (1); \
             1 did not open; stopped by --max-batches"
        );
    }

    #[test]
    fn the_total_adds_the_models_up_and_counts_those_not_clean() {
        let mut clean = ResealReport::new();
        clean.record_rewritten(3);
        clean.mark_complete();
        let mut held_back = ResealReport::new();
        held_back.record_rewritten(1);
        held_back.record_not_held("pii", 1);
        held_back.mark_complete();
        let mut total = Total::default();
        total.count(&clean);
        total.count(&held_back);
        assert_eq!(
            total.line(Action::Reseal, 2),
            "total: 4 rewritten, 0 skipped, 1 failed in 2 model(s), 1 not clean"
        );

        let stale = Total {
            stale: 7,
            unclean: 1,
            ..Total::default()
        };
        assert_eq!(
            stale.line(Action::Stale, 3),
            "total: 7 stale in 1 of 3 model(s)"
        );
    }
}
