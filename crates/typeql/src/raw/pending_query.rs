//! [`PendingQuery`]: a query about to run, and how its answer is read.

use std::future::{Future, IntoFuture};
use std::marker::PhantomData;
use std::pin::Pin;

use fundamental_core::model::typeql::RolePlayer;
use serde::de::DeserializeOwned;
use serde_json::Value as Json;
use tracing::debug;

use super::instances::Instances;
use super::query_kind::kind_of;
use super::{AsQuery, RowOf, RowReader, TypeqlRow, TypeqlTuple, Unchecked};
use crate::{
    Answer, Query, Row, TransactionKind, TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction,
};

/// Where a pending query runs.
#[derive(Debug, Clone, Copy)]
enum Scope<'a> {
    /// In a transaction of the pool's, opened for the query and of the kind it needs.
    Pool(&'a TypeqlPool),
    /// Inside this transaction, seeing what it wrote.
    Transaction(&'a TypeqlTransaction),
}

/// A query handed to [`TypeqlPool::query`] or [`TypeqlTransaction::query`]: it runs when it is
/// awaited, or when its answer is read into a type.
///
/// - `.await` answers the plain [`Answer`]: rows, documents or nothing.
/// - [`rows`](Self::rows) reads each row into a `#[derive(TypeqlRow)]` struct, and
///   [`tuples`](Self::tuples) into a tuple.
/// - [`documents`](Self::documents) reads each document of a `fetch` into a
///   `serde::Deserialize` type.
///
/// On a pool it runs in a transaction of its own: a read one, or a write one that is
/// committed when any stage inserts, puts, updates or deletes. A schema query is refused
/// there: the schema changes through [migrations](crate::migration).
///
/// ```no_run
/// use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlRow, typeql};
///
/// #[derive(TypeqlRow)]
/// struct Named {
///     n: String,
/// }
///
/// # async fn example(pool: &TypeqlPool, wanted: &str) -> Result<(), TypeqlError> {
/// let query = typeql! { match $p isa person, has name $n; $n == {wanted}; select $n; };
/// let named: Vec<Named> = pool.query(&query).rows().await?;
/// # let _ = named;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a query runs when it is awaited or read"]
pub struct PendingQuery<'a, S = Unchecked> {
    scope: Scope<'a>,
    query: TypeqlResult<&'a Query>,
    selection: Option<&'static [&'static str]>,
    /// `fn() -> S`, so the selection cannot change the auto traits.
    selected: PhantomData<fn() -> S>,
}

impl<'a, S> PendingQuery<'a, S> {
    /// `query`, to run in a transaction of `pool`'s.
    pub(crate) fn on_pool<Q>(pool: &'a TypeqlPool, query: &'a Q) -> Self
    where
        Q: AsQuery<Selected = S> + ?Sized,
    {
        Self::of(Scope::Pool(pool), query)
    }

    /// `query`, to run inside `tx`.
    pub(crate) fn within<Q>(tx: &'a TypeqlTransaction, query: &'a Q) -> Self
    where
        Q: AsQuery<Selected = S> + ?Sized,
    {
        Self::of(Scope::Transaction(tx), query)
    }

    fn of<Q>(scope: Scope<'a>, query: &'a Q) -> Self
    where
        Q: AsQuery<Selected = S> + ?Sized,
    {
        Self {
            scope,
            query: query.checked(),
            selection: query.selection(),
            selected: PhantomData,
        }
    }

    /// Runs the query and answers what it returned, as it came.
    ///
    /// # Errors
    /// What [`TypeqlTransaction::query`] refuses; on a pool also
    /// [`TypeqlError::SchemaQuery`] for a schema query, and what beginning or committing its
    /// transaction refuses.
    pub async fn answer(self) -> TypeqlResult<Answer> {
        let query = self.query?;
        match self.scope {
            Scope::Transaction(tx) => tx.execute(query).await,
            Scope::Pool(pool) => match kind_of(query)? {
                TransactionKind::Write => {
                    pool.transaction(async |tx| tx.execute(query).await).await
                }
                _ => pool.read(async |tx| tx.execute(query).await).await,
            },
        }
    }

    /// Runs the query and reads each row into an `R`, a `#[derive(TypeqlRow)]` struct whose
    /// fields are named as the query's variables.
    ///
    /// A field that is a model is read whole: the attributes of every such instance, and a
    /// relation's players, are read by a second query in the same transaction, and its
    /// encrypted fields are opened with the pool's key manager, as a repository opens them.
    ///
    /// # Errors
    /// What [`answer`](Self::answer) refuses, [`TypeqlError::Column`] when a row does not hold
    /// what a field reads, [`TypeqlError::Decode`] when an instance is not its model, and
    /// [`TypeqlError::NoKeyManager`] or [`TypeqlError::Sealed`] when an encrypted field of a
    /// model is not opened.
    pub async fn rows<R: RowOf<S>>(self) -> TypeqlResult<Vec<R>> {
        let mut models = Vec::new();
        R::each_model(&mut |variable, players| models.push((variable, players)));
        self.read(models, <R as TypeqlRow>::read).await
    }

    /// Runs the query and reads each row into a tuple, in the order the query selects its
    /// variables.
    ///
    /// # Errors
    /// What [`rows`](Self::rows) refuses, and [`TypeqlError::Column`] when the query's
    /// selection is not known (it is no `typeql!` query ending in a `select` or a `reduce`)
    /// or selects another number of variables.
    pub async fn tuples<T: TypeqlTuple<K>, K>(self) -> TypeqlResult<Vec<T>> {
        let Some(variables) = self.selection else {
            return Err(TypeqlError::Column {
                variable: "#0".to_owned(),
                reason: "the order of the query's variables is not known: read a tuple from a \
                         `typeql!` query that ends in a `select` or a `reduce`, or read a \
                         `#[derive(TypeqlRow)]` struct"
                    .to_owned(),
            });
        };
        let mut models = Vec::new();
        T::each_model(variables, &mut |variable, players| {
            models.push((variable, players));
        });
        self.read(models, |reader| T::read(reader, variables)).await
    }

    /// Runs the query and reads each document of its `fetch` into a `T`.
    ///
    /// ```no_run
    /// use fundamental_typeql::{TypeqlError, TypeqlPool, typeql};
    ///
    /// #[derive(serde::Deserialize)]
    /// struct Profile {
    ///     name: String,
    ///     employers: Vec<Employer>,
    /// }
    ///
    /// #[derive(serde::Deserialize)]
    /// struct Employer {
    ///     name: String,
    /// }
    ///
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let query = typeql! {
    ///     match $p isa person, has name $n;
    ///     fetch {
    ///         "name": $n,
    ///         "employers": [
    ///             match $e isa employment, links (employee: $p, employer: $c); $c has name $cn;
    ///             fetch { "name": $cn };
    ///         ],
    ///     };
    /// };
    /// let profiles: Vec<Profile> = pool.query(&query).documents().await?;
    /// # let _ = profiles;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// What [`answer`](Self::answer) refuses, and [`TypeqlError::Document`] when a document is
    /// not a `T`, naming the path that could not be read.
    pub async fn documents<T: DeserializeOwned>(self) -> TypeqlResult<Vec<T>> {
        let documents = self.answer().await?.into_documents();
        debug!(documents = documents.len(), "fetched documents read");
        documents.into_iter().map(document).collect()
    }

    /// Runs the query, reads the instances of `models`, and reads each row with `read`.
    async fn read<R>(
        self,
        models: Vec<(&'static str, &'static [RolePlayer])>,
        read: impl Fn(&RowReader<'_>) -> TypeqlResult<R>,
    ) -> TypeqlResult<Vec<R>> {
        let query = self.query?;
        let (rows, instances) = match self.scope {
            Scope::Transaction(tx) => with_instances(tx, query, &models).await?,
            Scope::Pool(pool) => match kind_of(query)? {
                TransactionKind::Write => {
                    pool.transaction(async |tx| with_instances(tx, query, &models).await)
                        .await?
                }
                _ => {
                    pool.read(async |tx| with_instances(tx, query, &models).await)
                        .await?
                }
            },
        };
        debug!(rows = rows.len(), models = models.len(), "typed rows read");
        rows.iter()
            .map(|row| read(&RowReader::new(row, &instances)))
            .collect()
    }
}

impl<'a, S: 'a> IntoFuture for PendingQuery<'a, S> {
    type Output = TypeqlResult<Answer>;
    type IntoFuture = Pin<Box<dyn Future<Output = TypeqlResult<Answer>> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.answer())
    }
}

/// The rows of `query`, and the instances they hold for `models`, read inside `tx`.
async fn with_instances(
    tx: &TypeqlTransaction,
    query: &Query,
    models: &[(&'static str, &'static [RolePlayer])],
) -> TypeqlResult<(Vec<Row>, Instances)> {
    let rows = tx.execute(query).await?.into_rows();
    let instances = Instances::load(tx, &rows, models).await?;
    Ok((rows, instances))
}

/// One fetched document, as a `T`.
fn document<T: DeserializeOwned>(document: Json) -> TypeqlResult<T> {
    serde_path_to_error::deserialize(document).map_err(|error| TypeqlError::Document {
        path: error.path().to_string(),
        reason: error.inner().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use serde_json::json;

    use super::*;

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Profile {
        name: String,
        employers: Vec<Employer>,
    }

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Employer {
        name: String,
    }

    #[test]
    fn a_nested_document_is_read_into_its_type() {
        let read: Profile = document(json!({
            "name": "Ada",
            "employers": [{ "name": "Acme" }],
        }))
        .expect("read");
        assert_eq!(read.name, "Ada");
        assert_eq!(read.employers[0].name, "Acme");
    }

    #[test]
    fn a_document_that_is_not_its_type_names_the_path_that_failed() {
        let refused = document::<Profile>(json!({
            "name": "Ada",
            "employers": [{ "name": "Acme" }, { "name": 7 }],
        }))
        .expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_023");
        assert!(
            matches!(&refused, TypeqlError::Document { path, .. } if path == "employers[1].name"),
            "{refused:?}"
        );
    }
}
