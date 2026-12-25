use std::{fmt, mem, sync::Arc};

use fundamental_core::model::typeql::Value;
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

use super::{Answer, MemoryError, TransactionKind, reader::Reader, store::Store, values};

/// One transaction on a [`MemoryTypedb`](super::MemoryTypedb), behaving as one on a server.
///
/// - It reads the database as it was when the transaction began, and its own writes.
/// - A query that does not parse, and a read that fails, leave it open.
/// - A write or a schema query that fails closes it: the engine does not undo the part it had
///   applied, so a server ends the transaction, and so does this. Every later operation is
///   refused with [`MemoryError::Closed`].
/// - [`commit`](Self::commit) ends it whether it succeeds or not; [`rollback`](Self::rollback)
///   drops its writes and leaves it open.
/// - Dropped without a commit, its writes are gone.
///
/// It is `Send`, and every operation blocks the calling thread until the engine is done.
pub struct MemoryTransaction {
    // Declared before the store, so that the engine's transaction ends before the database.
    state: State,
    kind: TransactionKind,
    _store: Arc<Store>,
}

/// The engine's transaction, or why there is none any more.
enum State {
    Read(TransactionRead<WALClient>),
    Write(TransactionWrite<WALClient>),
    Schema(TransactionSchema<WALClient>),
    Closed(String),
}

/// The transaction service's refusals, with its codes and its sentences.
const SCHEMA_QUERY_NEEDS_SCHEMA: MemoryError = MemoryError::Refused {
    code: "TSV8",
    message: "Schema modification queries require schema transactions.",
};
const WRITE_NEEDS_WRITE: MemoryError = MemoryError::Refused {
    code: "TSV9",
    message: "Data modification queries require either write or schema transactions.",
};
const READ_CANNOT_COMMIT: MemoryError = MemoryError::Refused {
    code: "TSV2",
    message: "Read transactions cannot be committed.",
};
const READ_CANNOT_ROLL_BACK: MemoryError = MemoryError::Refused {
    code: "TSV3",
    message: "Read transactions cannot be rolled back, since they never contain writes.",
};

/// What the state reads while the engine holds the transaction: seen only if the engine
/// panicked in the middle of a query.
const ENGINE_PANICKED: &str = "the engine panicked during an earlier query";

impl MemoryTransaction {
    /// Opens a transaction of `kind` on the store's database.
    pub(crate) fn open(store: Arc<Store>, kind: TransactionKind) -> Result<Self, MemoryError> {
        let (database, options) = (store.database(), TransactionOptions::default());
        let state = match kind {
            TransactionKind::Read => TransactionRead::open(database, options).map(State::Read),
            TransactionKind::Write => TransactionWrite::open(database, options).map(State::Write),
            TransactionKind::Schema => {
                TransactionSchema::open(database, options).map(State::Schema)
            }
        };
        let state = state.map_err(|error| MemoryError::engine(&error))?;
        Ok(Self {
            state,
            kind,
            _store: store,
        })
    }

    /// The kind the transaction was begun as.
    #[must_use]
    pub const fn kind(&self) -> TransactionKind {
        self.kind
    }

    /// Whether the transaction still takes operations: `false` once a write or a schema query
    /// has failed.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        !matches!(self.state, State::Closed(_))
    }

    /// Runs one TypeQL query: a schema query, a write pipeline or a read pipeline.
    ///
    /// `given` binds the variables of the query's `given` stage, each by its name without the
    /// `$`, as one row: `given $name: string; insert $p isa person, has name == $name;` with
    /// `&[("name", Value::String(..))]`. A value is never written into the query's text.
    ///
    /// # Errors
    ///
    /// - [`MemoryError::Engine`] when the engine refuses the query, with its root code: `TQL0`
    ///   for a query that does not parse, `CNT9` for a duplicate key. After a failed write or
    ///   schema query the transaction is closed.
    /// - [`MemoryError::Refused`] for a write in a read transaction (`TSV9`) and a schema query
    ///   outside a schema transaction (`TSV8`); the transaction stays open.
    /// - [`MemoryError::Closed`] when an earlier failure closed the transaction.
    /// - [`MemoryError::UnsupportedValue`] for a value, given or answered, of a type that
    ///   cannot cross this API yet.
    #[instrument(level = "debug", skip_all, fields(kind = ?self.kind, given = given.len()))]
    pub fn query(&mut self, text: &str, given: &[(&str, Value)]) -> Result<Answer, MemoryError> {
        let parsed = self.parse(text)?;
        let given = given_rows(given)?;
        match parsed {
            ParsedQuery::Schema(query) => self.schema_query(query, text),
            ParsedQuery::Pipeline(pipeline) if is_write(&pipeline) => {
                self.write(pipeline, given, text)
            }
            ParsedQuery::Pipeline(pipeline) => self.read(&pipeline, given, text),
        }
    }

    /// Commits the transaction's writes, and ends it either way.
    ///
    /// # Errors
    ///
    /// - [`MemoryError::Engine`] when the engine refuses the commit: `CNT5` for a cardinality
    ///   that does not hold, `STC2` for a conflict with a transaction that committed first.
    /// - [`MemoryError::Refused`] (`TSV2`) for a read transaction.
    /// - [`MemoryError::Closed`] when an earlier failure closed the transaction.
    #[instrument(level = "debug", skip_all, fields(kind = ?self.kind))]
    pub fn commit(mut self) -> Result<(), MemoryError> {
        match mem::replace(
            &mut self.state,
            State::Closed("it was committed".to_owned()),
        ) {
            State::Write(transaction) => {
                let (profile, intent) = transaction.finalise();
                commit_intent(profile, intent)
            }
            State::Schema(transaction) => {
                let (profile, intent) = transaction.finalise();
                commit_intent(profile, intent)
            }
            State::Read(_) => Err(READ_CANNOT_COMMIT),
            State::Closed(reason) => Err(MemoryError::Closed { reason }),
        }
    }

    /// Drops every write the transaction has made and leaves it open.
    ///
    /// # Errors
    ///
    /// - [`MemoryError::Refused`] (`TSV3`) for a read transaction, which a server then closes,
    ///   and so does this.
    /// - [`MemoryError::Closed`] when an earlier failure closed the transaction.
    #[instrument(level = "debug", skip_all, fields(kind = ?self.kind))]
    pub fn rollback(&mut self) -> Result<(), MemoryError> {
        match &mut self.state {
            State::Write(transaction) => transaction.rollback(),
            State::Schema(transaction) => transaction.rollback(),
            State::Read(_) => {
                self.state = State::Closed("a read transaction was rolled back".to_owned());
                return Err(READ_CANNOT_ROLL_BACK);
            }
            State::Closed(reason) => {
                return Err(MemoryError::Closed {
                    reason: reason.clone(),
                });
            }
        }
        debug!("writes dropped");
        Ok(())
    }

    /// The schema the transaction sees, as one `define` query: every type, then every function.
    ///
    /// # Errors
    ///
    /// [`MemoryError::Engine`] when the engine cannot read the schema, and
    /// [`MemoryError::Closed`] when an earlier failure closed the transaction.
    #[instrument(level = "debug", skip_all, fields(kind = ?self.kind))]
    pub fn schema(&self) -> Result<String, MemoryError> {
        let schema = match &self.state {
            State::Read(transaction) => transaction.schema(),
            State::Write(transaction) => transaction.schema(),
            State::Schema(transaction) => transaction.schema(),
            State::Closed(reason) => {
                return Err(MemoryError::Closed {
                    reason: reason.clone(),
                });
            }
        };
        schema.map_err(|error| MemoryError::engine(&error))
    }

    fn parse(&self, text: &str) -> Result<ParsedQuery, MemoryError> {
        let queries = match &self.state {
            State::Read(transaction) => &transaction.query_manager,
            State::Write(transaction) => &transaction.query_manager,
            State::Schema(transaction) => &transaction.query_manager,
            State::Closed(reason) => {
                return Err(MemoryError::Closed {
                    reason: reason.clone(),
                });
            }
        };
        queries
            .parse(text)
            .map_err(|error| MemoryError::engine(&error))
    }

    fn schema_query(&mut self, query: SchemaQuery, text: &str) -> Result<Answer, MemoryError> {
        match mem::replace(&mut self.state, State::Closed(ENGINE_PANICKED.to_owned())) {
            State::Schema(transaction) => {
                let (transaction, result) =
                    execute_schema_query(transaction, query, text.to_owned());
                match result {
                    Ok(()) => {
                        self.state = State::Schema(transaction);
                        Ok(Answer::Done)
                    }
                    Err(error) => Err(self.close("a schema query", MemoryError::engine(&error))),
                }
            }
            other => Err(self.refuse(other, SCHEMA_QUERY_NEEDS_SCHEMA)),
        }
    }

    fn write(
        &mut self,
        pipeline: Arc<Pipeline>,
        given: Option<GivenRowsSimple>,
        text: &str,
    ) -> Result<Answer, MemoryError> {
        let (options, interrupt) = (
            QueryOptions::default_grpc(),
            ExecutionInterrupt::new_uninterruptible(),
        );
        let result = match mem::replace(&mut self.state, State::Closed(ENGINE_PANICKED.to_owned()))
        {
            State::Write(transaction) => {
                let (transaction, result) = execute_write_query_in_write(
                    transaction,
                    options,
                    pipeline,
                    given,
                    text.to_owned(),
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
                    text.to_owned(),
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
            other => return Err(self.refuse(other, WRITE_NEEDS_WRITE)),
        };
        result.unwrap_or_else(|error| Err(self.close("a write query", MemoryError::engine(&error))))
    }

    fn read(
        &self,
        pipeline: &Pipeline,
        given: Option<GivenRowsSimple>,
        text: &str,
    ) -> Result<Answer, MemoryError> {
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
            State::Closed(reason) => Err(MemoryError::Closed {
                reason: reason.clone(),
            }),
        }
    }

    /// Ends the transaction over a failure the engine cannot undo, and hands the failure back.
    fn close(&mut self, what: &str, error: MemoryError) -> MemoryError {
        debug!(code = error.code(), what, "transaction closed by a failure");
        self.state = State::Closed(format!("{what} failed with {}", error.code()));
        error
    }

    /// Puts back a state the operation does not apply to, and says why it does not.
    fn refuse(&mut self, state: State, refusal: MemoryError) -> MemoryError {
        let error = match &state {
            State::Closed(reason) => MemoryError::Closed {
                reason: reason.clone(),
            },
            _ => refusal,
        };
        self.state = state;
        error
    }
}

impl fmt::Debug for MemoryTransaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTransaction")
            .field("kind", &self.kind)
            .field("open", &self.is_open())
            .finish()
    }
}

/// A transaction crosses threads, as the asynchronous seam above it needs.
const _: fn() = || {
    fn assert_send<T: Send>() {}
    assert_send::<MemoryTransaction>();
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

/// The values as the one row of a `given` stage; `None` when there are none.
fn given_rows(given: &[(&str, Value)]) -> Result<Option<GivenRowsSimple>, MemoryError> {
    if given.is_empty() {
        return Ok(None);
    }
    let variables = given
        .iter()
        .map(|(name, _)| name.strip_prefix('$').unwrap_or(name).to_owned())
        .collect();
    let row = given
        .iter()
        .map(|(_, value)| values::to_engine(value).map(GivenRowEntry::Value))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(GivenRowsSimple {
        variables,
        rows: vec![row],
    }))
}

/// Commits what a transaction finalised to, unless it changed nothing, as a server does.
fn commit_intent<I, E>(
    mut profile: TransactionProfile,
    intent: Result<I, E>,
) -> Result<(), MemoryError>
where
    I: CommitIntent,
    I::Error: TypeDBError + Sync,
    E: TypeDBError + Sync,
{
    let intent = intent.map_err(|error| MemoryError::engine(&error))?;
    if !intent.has_changes() {
        debug!("nothing to commit");
        return Ok(());
    }
    intent
        .commit(profile.commit_profile())
        .map_err(|error| MemoryError::engine(&error))
}

/// The answer of a write the engine has applied.
fn write_answer<S: ReadableSnapshot>(
    answer: WriteQueryAnswer,
    reader: &Reader<'_, S>,
) -> Result<Answer, MemoryError> {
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
) -> Result<Answer, MemoryError> {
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
        .map_err(|error| MemoryError::engine(&error))?;
    let reader = Reader {
        snapshot: snapshot.as_ref(),
        types: managers.types,
        things: managers.things,
    };
    let interrupt = ExecutionInterrupt::new_uninterruptible();
    let failed = |error: Box<PipelineExecutionError>| {
        MemoryError::engine(&QueryError::ReadPipelineExecution {
            source_query: text.to_owned(),
            typedb_source: error,
        })
    };
    if prepared.has_fetch() {
        let (documents, context) = prepared
            .into_documents_iterator(interrupt)
            .map_err(|(error, _)| failed(error))?;
        let mut answers = Vec::new();
        for document in documents {
            let document = document.map_err(|error| MemoryError::engine(&error))?;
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
        let row = row.map_err(|error| MemoryError::engine(&error))?;
        answers.push(reader.row(&row, &columns)?);
    }
    Ok(Answer::Rows(answers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_given_values_make_no_given_rows() {
        assert!(given_rows(&[]).unwrap().is_none());
    }

    #[test]
    fn given_values_make_one_row_named_without_the_dollar() {
        let rows = given_rows(&[
            ("$name", Value::String("a".into())),
            ("age", Value::Integer(3)),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(rows.variables, ["name", "age"]);
        assert_eq!(rows.rows.len(), 1);
        assert_eq!(rows.rows[0].len(), 2);
    }
}
