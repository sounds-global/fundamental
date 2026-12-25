//! One transaction of the engine, behaving as one a driver holds on a server.

use std::{fmt, mem, sync::Arc, time::Duration};

use fundamental_typeql::{Answer, Query, TransactionKind, TypeqlResult};
use tracing::{debug, instrument};
use typedb_concept::{thing::thing_manager::ThingManager, type_::type_manager::TypeManager};
use typedb_database::{
    query::{
        WriteQueryAnswer, execute_schema_query, execute_write_query_in_schema,
        execute_write_query_in_write,
    },
    transaction::{CommitIntent, TransactionRead, TransactionSchema, TransactionWrite},
};
use typedb_error::TypeDBError;
use typedb_executor::{ExecutionInterrupt, pipeline::PipelineExecutionError};
use typedb_function::function_manager::FunctionManager;
use typedb_lending_iterator::LendingIterator;
use typedb_options::{QueryOptions, TransactionOptions};
use typedb_query::{
    error::QueryError,
    given_rows::{GivenRowEntry, GivenRowsSimple},
    query_cache::ParsedQuery,
    query_manager::QueryManager,
};
use typedb_resource::profile::TransactionProfile;
use typedb_storage::{durability_client::WALClient, snapshot::ReadableSnapshot};
use typedb_typeql::query::{Pipeline, SchemaQuery, stage::Stage};

use super::{
    Report, Store,
    reader::Reader,
    report::{
        DATA_COMMIT_FAILED, OPEN_FAILED, QUERY_FAILED, SCHEMA_COMMIT_FAILED, SCHEMA_QUERY_FAILED,
        closed,
    },
    values,
};

/// One transaction on a [`Store`]'s database, with what a server's transaction service adds
/// around the engine's.
///
/// - It reads the database as it was when the transaction began, and its own writes.
/// - A query that does not parse, a read that fails, and a query of the wrong kind for the
///   transaction leave it open.
/// - A write or a schema query that fails ends it: the engine does not undo the part it had
///   applied, so a server ends the transaction, and so does this. Every later operation is
///   answered with the refusal that ended it, as a driver answers.
/// - A commit and a rollback end it.
/// - Dropped without a commit, its writes are gone.
///
/// It is `Send`, and every operation blocks the calling thread until the engine is done.
pub(crate) struct EngineTransaction {
    // Declared before the store, so that the engine's transaction ends before the database.
    state: State,
    _store: Arc<Store>,
}

/// The engine's transaction, or what ended it.
enum State {
    Read(TransactionRead<WALClient>),
    Write(TransactionWrite<WALClient>),
    Schema(TransactionSchema<WALClient>),
    /// Ended: by the refusal held, or with none by a commit, a rollback or its timeout.
    Ended(Option<Report>),
}

impl EngineTransaction {
    /// Opens a transaction of `kind`, waiting for the schema lock no longer than
    /// `schema_lock_timeout`.
    pub(crate) fn open(
        store: Arc<Store>,
        kind: TransactionKind,
        schema_lock_timeout: Duration,
    ) -> TypeqlResult<Self> {
        let database = store.database();
        let options = TransactionOptions {
            schema_lock_acquire_timeout_millis: u64::try_from(schema_lock_timeout.as_millis())
                .unwrap_or(u64::MAX),
            ..TransactionOptions::default()
        };
        let state = match kind {
            TransactionKind::Read => TransactionRead::open(database, options).map(State::Read),
            TransactionKind::Write => TransactionWrite::open(database, options).map(State::Write),
            TransactionKind::Schema => {
                TransactionSchema::open(database, options).map(State::Schema)
            }
        };
        let state = state.map_err(|error| Report::of(&error, OPEN_FAILED).error())?;
        Ok(Self {
            state,
            _store: store,
        })
    }

    /// Runs one query: a schema query, a write pipeline or a read pipeline.
    #[instrument(level = "debug", skip_all, fields(bound = query.bindings().len()))]
    pub(crate) fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        // The values are turned first, as the driver's backend turns them before it sends.
        let given = given_rows(query)?;
        let text = query.to_typeql();
        match self.parse(&text)? {
            ParsedQuery::Schema(schema) => self.schema_query(schema, text),
            ParsedQuery::Pipeline(pipeline) if is_write(&pipeline) => {
                self.write(pipeline, given, text)
            }
            ParsedQuery::Pipeline(pipeline) => self.read(&pipeline, given, &text),
        }
    }

    /// Commits the transaction's writes, and ends it either way.
    #[instrument(level = "debug", skip_all)]
    pub(crate) fn commit(&mut self) -> TypeqlResult<()> {
        match mem::replace(&mut self.state, State::Ended(None)) {
            State::Write(transaction) => {
                let (profile, intent) = transaction.finalise();
                commit_intent(profile, intent, DATA_COMMIT_FAILED)
            }
            State::Schema(transaction) => {
                let (profile, intent) = transaction.finalise();
                commit_intent(profile, intent, SCHEMA_COMMIT_FAILED)
            }
            State::Read(_) => {
                Err(Report::service("TSV2", "Read transactions cannot be committed.").error())
            }
            State::Ended(by) => {
                let refused = closed(by.as_ref());
                self.state = State::Ended(by);
                Err(refused)
            }
        }
    }

    /// Drops every write the transaction has made, and ends it. A transaction that has
    /// already ended has nothing left to drop.
    #[instrument(level = "debug", skip_all)]
    pub(crate) fn rollback(&mut self) -> TypeqlResult<()> {
        let ended = match mem::replace(&mut self.state, State::Ended(None)) {
            State::Write(mut transaction) => {
                transaction.rollback();
                None
            }
            State::Schema(mut transaction) => {
                transaction.rollback();
                None
            }
            State::Read(_) => Some(Report::service(
                "TSV3",
                "Read transactions cannot be rolled back, since they never contain writes.",
            )),
            State::Ended(by) => {
                self.state = State::Ended(by);
                return Ok(());
            }
        };
        ended.map_or(Ok(()), |refusal| Err(self.end(refusal)))
    }

    /// Ends a transaction that is not to be committed, as closing one does on a server: a
    /// read transaction ends with no refusal, and any other loses its writes.
    #[instrument(level = "debug", skip_all)]
    pub(crate) fn close(&mut self) -> TypeqlResult<()> {
        if matches!(self.state, State::Read(_)) {
            self.state = State::Ended(None);
            return Ok(());
        }
        self.rollback()
    }

    /// Ends the transaction as its timeout does on a server: with no refusal, its writes gone.
    pub(crate) fn expire(&mut self) {
        if !matches!(self.state, State::Ended(_)) {
            debug!("transaction ended by its timeout");
            self.state = State::Ended(None);
        }
    }

    fn parse(&self, text: &str) -> TypeqlResult<ParsedQuery> {
        let queries = match &self.state {
            State::Read(transaction) => &transaction.query_manager,
            State::Write(transaction) => &transaction.query_manager,
            State::Schema(transaction) => &transaction.query_manager,
            State::Ended(by) => return Err(closed(by.as_ref())),
        };
        queries
            .parse(text)
            .map_err(|error| Report::of(&error, QUERY_FAILED).error())
    }

    fn schema_query(&mut self, query: SchemaQuery, text: String) -> TypeqlResult<Answer> {
        match mem::replace(&mut self.state, State::Ended(None)) {
            State::Schema(transaction) => {
                let (transaction, result) = execute_schema_query(transaction, query, text);
                match result {
                    Ok(()) => {
                        self.state = State::Schema(transaction);
                        Ok(Answer::Done)
                    }
                    Err(error) => Err(self.end(Report::of(&error, SCHEMA_QUERY_FAILED))),
                }
            }
            other => Err(self.keep(
                other,
                &Report::service(
                    "TSV8",
                    "Schema modification queries require schema transactions.",
                ),
            )),
        }
    }

    fn write(
        &mut self,
        pipeline: Arc<Pipeline>,
        given: Option<GivenRowsSimple>,
        text: String,
    ) -> TypeqlResult<Answer> {
        let (options, interrupt) = (
            QueryOptions::default_grpc(),
            ExecutionInterrupt::new_uninterruptible(),
        );
        let result = match mem::replace(&mut self.state, State::Ended(None)) {
            State::Write(transaction) => {
                let (transaction, result) = execute_write_query_in_write(
                    transaction,
                    options,
                    pipeline,
                    given,
                    text,
                    interrupt,
                );
                let reader = Reader {
                    snapshot: transaction.snapshot.as_ref(),
                    types: &transaction.type_manager,
                    things: &transaction.thing_manager,
                };
                let answer = result.map(|answer| write_answer(answer, &reader));
                self.state = State::Write(transaction);
                answer
            }
            State::Schema(transaction) => {
                let (transaction, result) = execute_write_query_in_schema(
                    transaction,
                    options,
                    pipeline,
                    given,
                    text,
                    interrupt,
                );
                let reader = Reader {
                    snapshot: transaction.snapshot.as_ref(),
                    types: &transaction.type_manager,
                    things: &transaction.thing_manager,
                };
                let answer = result.map(|answer| write_answer(answer, &reader));
                self.state = State::Schema(transaction);
                answer
            }
            other => {
                return Err(self.keep(
                    other,
                    &Report::service(
                        "TSV9",
                        "Data modification queries require either write or schema transactions.",
                    ),
                ));
            }
        };
        result.unwrap_or_else(|error| Err(self.end(Report::of(&error, &[]))))
    }

    fn read(
        &self,
        pipeline: &Pipeline,
        given: Option<GivenRowsSimple>,
        text: &str,
    ) -> TypeqlResult<Answer> {
        match &self.state {
            State::Read(transaction) => {
                let managers = Managers {
                    types: &transaction.type_manager,
                    things: &transaction.thing_manager,
                    functions: &transaction.function_manager,
                    queries: &transaction.query_manager,
                };
                read_pipeline(
                    transaction.snapshot.clone(),
                    &managers,
                    pipeline,
                    given,
                    text,
                )
            }
            State::Write(transaction) => {
                let managers = Managers {
                    types: &transaction.type_manager,
                    things: &transaction.thing_manager,
                    functions: &transaction.function_manager,
                    queries: &transaction.query_manager,
                };
                read_pipeline(
                    transaction.snapshot.clone(),
                    &managers,
                    pipeline,
                    given,
                    text,
                )
            }
            State::Schema(transaction) => {
                let managers = Managers {
                    types: &transaction.type_manager,
                    things: &transaction.thing_manager,
                    functions: &transaction.function_manager,
                    queries: &transaction.query_manager,
                };
                read_pipeline(
                    transaction.snapshot.clone(),
                    &managers,
                    pipeline,
                    given,
                    text,
                )
            }
            State::Ended(by) => Err(closed(by.as_ref())),
        }
    }

    /// Ends the transaction over a failure the engine cannot undo, and hands the failure back.
    fn end(&mut self, refusal: Report) -> fundamental_typeql::TypeqlError {
        debug!(code = refusal.code(), "transaction ended by a failure");
        let refused = refusal.error();
        self.state = State::Ended(Some(refusal));
        refused
    }

    /// Puts back a state the operation does not apply to, and says why it does not.
    fn keep(&mut self, state: State, refusal: &Report) -> fundamental_typeql::TypeqlError {
        let refused = match &state {
            State::Ended(by) => closed(by.as_ref()),
            _ => refusal.error(),
        };
        self.state = state;
        refused
    }
}

impl fmt::Debug for EngineTransaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = match &self.state {
            State::Read(_) => "read",
            State::Write(_) => "write",
            State::Schema(_) => "schema",
            State::Ended(_) => "ended",
        };
        f.debug_struct("EngineTransaction")
            .field("state", &state)
            .finish()
    }
}

/// A transaction crosses threads, as the asynchronous seam above it needs.
const _: fn() = || {
    fn assert_send<T: Send>() {}
    assert_send::<EngineTransaction>();
};

/// The four managers of an engine transaction a read needs.
struct Managers<'a> {
    types: &'a Arc<TypeManager>,
    things: &'a Arc<ThingManager>,
    functions: &'a Arc<FunctionManager>,
    queries: &'a QueryManager,
}

/// Whether the pipeline writes, as a server decides it: by an insert, put, delete or update
/// stage.
fn is_write(pipeline: &Pipeline) -> bool {
    pipeline.stages.iter().any(|stage| {
        matches!(
            stage,
            Stage::Insert(_) | Stage::Put(_) | Stage::Delete(_) | Stage::Update(_)
        )
    })
}

/// The bound values as the one row of the query's `given` stage; `None` when there are none.
fn given_rows(query: &Query) -> TypeqlResult<Option<GivenRowsSimple>> {
    let bindings = query.bindings();
    if bindings.is_empty() {
        return Ok(None);
    }
    let variables = bindings.iter().map(|(name, _)| name.clone()).collect();
    let row = bindings
        .iter()
        .map(|(_, value)| values::to_engine(value).map(GivenRowEntry::Value))
        .collect::<TypeqlResult<Vec<_>>>()?;
    Ok(Some(GivenRowsSimple {
        variables,
        rows: vec![row],
    }))
}

/// Commits what a transaction finalised to, unless it changed nothing, as a server does.
fn commit_intent<I, E>(
    mut profile: TransactionProfile,
    intent: Result<I, E>,
    wrappers: &[&str],
) -> TypeqlResult<()>
where
    I: CommitIntent,
    I::Error: TypeDBError + Sync,
    E: TypeDBError + Sync,
{
    let intent = intent.map_err(|error| Report::of(&error, wrappers).error())?;
    if !intent.has_changes() {
        debug!("nothing to commit");
        return Ok(());
    }
    intent
        .commit(profile.commit_profile())
        .map_err(|error| Report::of(&error, wrappers).error())
}

/// The answer of a write the engine has applied.
fn write_answer<S: ReadableSnapshot>(
    answer: WriteQueryAnswer,
    reader: &Reader<'_, S>,
) -> TypeqlResult<Answer> {
    answer.answer.either(
        |(columns, batch, _structure)| {
            let mut rows = Vec::with_capacity(batch.len());
            let mut batch = batch.into_iterator();
            while let Some(row) = batch.next() {
                rows.push(reader.row(&row, &columns)?);
            }
            Ok(Answer::Rows(rows))
        },
        |(parameters, documents)| {
            let documents = documents
                .into_iter()
                .map(|document| reader.document(document, &parameters));
            documents.collect::<Result<_, _>>().map(Answer::Documents)
        },
    )
}

/// Runs a pipeline that writes nothing on the transaction's snapshot and collects its answers.
///
/// Every clone of the snapshot made here is dropped on return: a write or a commit needs the
/// transaction to be the snapshot's only owner.
fn read_pipeline<S: ReadableSnapshot + 'static>(
    snapshot: Arc<S>,
    managers: &Managers<'_>,
    pipeline: &Pipeline,
    given: Option<GivenRowsSimple>,
    text: &str,
) -> TypeqlResult<Answer> {
    let prepared = managers
        .queries
        .prepare_read_pipeline(
            snapshot.clone(),
            managers.types,
            managers.things.clone(),
            managers.functions.clone(),
            pipeline,
            given,
            text,
            None,
        )
        .map_err(|error| Report::of(&error, &[]).error())?;
    let reader = Reader {
        snapshot: snapshot.as_ref(),
        types: managers.types,
        things: managers.things,
    };
    let interrupt = ExecutionInterrupt::new_uninterruptible();
    let failed = |error: Box<PipelineExecutionError>| {
        let failure = QueryError::ReadPipelineExecution {
            source_query: text.to_owned(),
            typedb_source: error,
        };
        Report::of(&failure, &[]).error()
    };
    if prepared.has_fetch() {
        let (documents, context) = prepared
            .into_documents_iterator(interrupt)
            .map_err(|(error, _)| failed(error))?;
        let mut answers = Vec::new();
        for document in documents {
            let document = document.map_err(|error| Report::of(&error, &[]).error())?;
            answers.push(reader.document(document, &context.parameters)?);
        }
        return Ok(Answer::Documents(answers));
    }
    let mut columns: Vec<_> = prepared
        .rows_positions()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect();
    columns.sort();
    let (mut rows, _context) = prepared
        .into_rows_iterator(interrupt)
        .map_err(|(error, _)| failed(error))?;
    let mut answers = Vec::new();
    while let Some(row) = rows.next() {
        let row = row.map_err(|error| Report::of(&error, &[]).error())?;
        answers.push(reader.row(&row, &columns)?);
    }
    Ok(Answer::Rows(answers))
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::Value;

    use super::*;

    #[test]
    fn no_bound_values_make_no_given_rows() {
        assert!(
            given_rows(&Query::new("match $p isa person;"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn bound_values_make_one_row_under_their_names() {
        let query = Query::new("match $p isa person;")
            .bind("name", Value::String("a".into()))
            .bind("age", Value::Integer(3));

        let rows = given_rows(&query).unwrap().unwrap();

        assert_eq!(rows.variables, ["name", "age"]);
        assert_eq!(rows.rows.len(), 1);
        assert_eq!(rows.rows[0].len(), 2);
    }
}
