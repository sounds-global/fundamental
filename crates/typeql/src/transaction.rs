//! [`TypeqlTransaction`]: one open transaction.

use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Utc;
use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::{TypeqlDb, TypeqlEntity, TypeqlRelation};
use fundamental_db::{
    DatabaseError, DatabaseResult, KeyedRepositoryTransaction, RepositoryTransaction,
    RepositoryTransactionSoftDelete, Transaction, TransactionScope,
};
use tokio::sync::Mutex;
use tracing::instrument;

use crate::deleted::Deleted;
use crate::sealer::Sealer;
use crate::telemetry::Telemetry;
use crate::transaction_end::TransactionEnd;
use crate::{
    Answer, AsQuery, BackendTransaction, PendingQuery, Query, TransactionKind, TypeqlError,
    TypeqlRelationRepository, TypeqlRepository, TypeqlResult, entity_ops, relation_ops,
};

/// One open TypeDB transaction.
///
/// Opened by [`TypeqlPool::begin`](crate::TypeqlPool::begin), or handed to the closure of
/// [`TypeqlPool::transaction`](crate::TypeqlPool::transaction). Dropped without
/// [`commit`](Self::commit), it is rolled back: its backend closes it, what it wrote is
/// discarded, and the pool's metrics count it as rolled back.
///
/// Its methods take `&self`, so repositories and queries can share one transaction; they run
/// one at a time. After a write is refused the server has closed the transaction: roll it
/// back and begin again.
pub struct TypeqlTransaction {
    /// A mutex and not `&mut self`: a repository borrows the transaction while the caller
    /// still holds it.
    inner: Mutex<Box<dyn BackendTransaction>>,
    kind: TransactionKind,
    /// Set when a query was refused as a conflict, so the retry loop sees it even when the
    /// closure flattened the error.
    conflicted: AtomicBool,
    /// The spans and metrics of the pool that opened it.
    telemetry: Telemetry,
    /// What seals and opens the encrypted fields of the models stored through it.
    sealer: Sealer,
    /// Records how it ended, once: as rolled back when it is dropped before either end.
    end: TransactionEnd,
}

impl TypeqlTransaction {
    /// Wraps a transaction a backend opened, observed by nothing.
    #[cfg(test)]
    pub(crate) fn new(inner: Box<dyn BackendTransaction>, kind: TransactionKind) -> Self {
        Self::observed(inner, kind, Telemetry::new())
    }

    /// Wraps a transaction a backend opened, observed by its pool's `telemetry`.
    pub(crate) fn observed(
        inner: Box<dyn BackendTransaction>,
        kind: TransactionKind,
        telemetry: Telemetry,
    ) -> Self {
        Self {
            inner: Mutex::new(inner),
            kind,
            conflicted: AtomicBool::new(false),
            end: TransactionEnd::of(kind, telemetry.clone()),
            telemetry,
            sealer: Sealer::default(),
        }
    }

    /// This transaction, sealing and opening encrypted fields with its pool's `sealer`.
    pub(crate) fn sealing(mut self, sealer: Sealer) -> Self {
        self.sealer = sealer;
        self
    }

    /// What seals and opens the encrypted fields of the models stored through it.
    pub(crate) const fn sealer(&self) -> &Sealer {
        &self.sealer
    }

    /// What this transaction may do.
    #[must_use]
    pub const fn kind(&self) -> TransactionKind {
        self.kind
    }

    /// Whether a query of this transaction was refused as an isolation conflict.
    pub(crate) fn conflicted(&self) -> bool {
        self.conflicted.load(Ordering::Acquire)
    }

    /// `query`, about to run inside this transaction: a [`Query`], or the
    /// [`TypedQuery`](crate::TypedQuery) `typeql!` makes. Its bound values travel beside its
    /// text.
    ///
    /// Awaited, it reads the whole [`Answer`]; [`rows`](PendingQuery::rows),
    /// [`tuples`](PendingQuery::tuples) and [`documents`](PendingQuery::documents) read the
    /// answer into types instead.
    ///
    /// ```no_run
    /// # use fundamental_typeql::{Query, TypeqlError, TypeqlTransaction};
    /// # async fn example(tx: &TypeqlTransaction) -> Result<(), TypeqlError> {
    /// let rows = tx.query(&Query::new("match $p isa person;")).await?.into_rows();
    /// # let _ = rows;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// When it runs: [`TypeqlError::InvalidBinding`] when a bound name is no identifier,
    /// [`TypeqlError::InvalidQuery`] when text written by hand compares two literals, which
    /// [is never sent](Query#what-is-refused-before-it-is-sent) and leaves the transaction
    /// open, otherwise the backend's error, classified by the server's code.
    pub fn query<'a, Q>(&'a self, query: &'a Q) -> PendingQuery<'a, Q::Selected>
    where
        Q: AsQuery + ?Sized,
    {
        PendingQuery::within(self, query)
    }

    /// Runs `query` and reads its whole answer.
    #[instrument(
        level = "debug",
        skip_all,
        fields(op = "query", kind = %self.kind, query = query.body(), bound = query.bindings().len()),
        err(level = "trace", Debug)
    )]
    pub(crate) async fn execute(&self, query: &Query) -> TypeqlResult<Answer> {
        if let Some(name) = query.invalid_binding() {
            return Err(TypeqlError::InvalidBinding {
                name: name.to_owned(),
            });
        }
        // The one way to the backend: what a server does not survive stops here.
        if let Some(reason) = query.refusal() {
            return Err(TypeqlError::InvalidQuery {
                reason: reason.to_owned(),
            });
        }
        let run = async { self.inner.lock().await.query(query).await };
        let outcome = self.telemetry.query(query, run).await;
        if outcome.as_ref().is_err_and(TypeqlError::is_conflict) {
            self.conflicted.store(true, Ordering::Release);
        }
        outcome
    }

    /// A repository of `E` that reads and writes inside this transaction.
    #[must_use]
    pub fn repository<E>(&self) -> TypeqlRepository<'_, E>
    where
        E: TypeqlEntity,
        E::Id: OwnedField,
    {
        TypeqlRepository::within(self)
    }

    /// Declares `E`'s attribute types, the roles it plays and its entity type. The
    /// transaction must be a
    /// [`Schema`](TransactionKind::Schema) one. See
    /// [`TypeqlPool::define`](crate::TypeqlPool::define).
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server refuses the definition.
    pub async fn define<E: TypeqlEntity>(&self) -> TypeqlResult<()> {
        self.query(&entity_ops::define_query::<E>()?).await?;
        Ok(())
    }

    /// A repository of the relation `R` that reads and writes inside this transaction.
    #[must_use]
    pub fn relations<R: TypeqlRelation>(&self) -> TypeqlRelationRepository<'_, R> {
        TypeqlRelationRepository::within(self)
    }

    /// Declares `R`'s attribute types, the roles it plays and its relation type. The
    /// transaction must be a
    /// [`Schema`](TransactionKind::Schema) one. See
    /// [`TypeqlPool::define_relation`](crate::TypeqlPool::define_relation).
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server refuses the definition.
    pub async fn define_relation<R: TypeqlRelation>(&self) -> TypeqlResult<()> {
        self.query(&relation_ops::define_query::<R>()?).await?;
        Ok(())
    }

    /// Commits what the transaction wrote, and ends it.
    ///
    /// # Errors
    /// [`TypeqlError::Cardinality`] for a missing key or required value,
    /// [`TypeqlError::Conflict`] when another transaction committed a conflicting change
    /// first, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "commit", kind = %self.kind), err(level = "trace", Debug))]
    pub async fn commit(self) -> TypeqlResult<()> {
        let commit = self.inner.into_inner().commit();
        let outcome = self.telemetry.step("commit", commit).await;
        self.end.ended(outcome.is_ok());
        outcome
    }

    /// Discards what the transaction wrote, and ends it.
    ///
    /// A [`Read`](TransactionKind::Read) transaction wrote nothing, and TypeDB refuses to
    /// roll one back (`TSV3`): it is closed instead, which is not a refusal.
    ///
    /// # Errors
    /// The backend's error when it could not be told.
    #[instrument(level = "debug", skip_all, fields(op = "rollback", kind = %self.kind), err(level = "trace", Debug))]
    pub async fn rollback(self) -> TypeqlResult<()> {
        let inner = self.inner.into_inner();
        let kind = self.kind;
        let rollback = async move {
            if kind == TransactionKind::Read {
                inner.close().await
            } else {
                inner.rollback().await
            }
        };
        let outcome = self.telemetry.step("rollback", rollback).await;
        self.end.ended(false);
        outcome
    }
}

impl std::fmt::Debug for TypeqlTransaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypeqlTransaction")
            .field("kind", &self.kind)
            .field("conflicted", &self.conflicted())
            .finish_non_exhaustive()
    }
}

impl TransactionScope<TypeqlDb> for TypeqlTransaction {}

impl Transaction<TypeqlDb> for TypeqlTransaction {
    async fn commit(self) -> DatabaseResult<()> {
        Self::commit(self).await.map_err(Into::into)
    }

    async fn rollback(self) -> DatabaseResult<()> {
        Self::rollback(self).await.map_err(Into::into)
    }
}

impl<E> RepositoryTransaction<E, TypeqlDb> for TypeqlTransaction
where
    E: TypeqlEntity + Clone + Send + Sync,
    E::Id: OwnedField + Send + Sync,
{
    type Id = E::Id;

    async fn insert(&mut self, model: &E) -> DatabaseResult<E> {
        entity_ops::insert(self, model).await?;
        Ok(model.clone())
    }

    async fn update(&mut self, model: &E) -> DatabaseResult<E> {
        entity_ops::update(self, model, Deleted::Hidden).await?;
        Ok(model.clone())
    }

    // A soft-deleted entity still holds its key: it is updated, and stays deleted.
    async fn upsert(&mut self, model: &E) -> DatabaseResult<E> {
        if entity_ops::exists::<E>(self, model.id(), Deleted::Included).await? {
            entity_ops::update(self, model, Deleted::Included).await?;
        } else {
            entity_ops::insert(self, model).await?;
        }
        Ok(model.clone())
    }

    // A soft-deleted entity still holds its key, so it is not absent.
    async fn insert_if_absent(&mut self, model: &E) -> DatabaseResult<Option<E>> {
        if entity_ops::exists::<E>(self, model.id(), Deleted::Included).await? {
            return Ok(None);
        }
        entity_ops::insert(self, model).await?;
        Ok(Some(model.clone()))
    }
}

impl<E> KeyedRepositoryTransaction<E, TypeqlDb> for TypeqlTransaction
where
    E: TypeqlEntity + Clone + Send + Sync,
    E::Id: OwnedField + Send + Sync,
{
    async fn find(&mut self, id: &E::Id) -> DatabaseResult<Option<E>> {
        Ok(entity_ops::find::<E>(self, id, Deleted::Hidden).await?)
    }

    async fn find_required(&mut self, id: &E::Id) -> DatabaseResult<E> {
        let found = entity_ops::find::<E>(self, id, Deleted::Hidden).await?;
        found.ok_or_else(|| {
            DatabaseError::from(TypeqlError::NotFound {
                entity: E::TYPE.label,
            })
        })
    }

    async fn exists(&mut self, id: &E::Id) -> DatabaseResult<bool> {
        Ok(entity_ops::exists::<E>(self, id, Deleted::Hidden).await?)
    }

    async fn delete(&mut self, id: &E::Id) -> DatabaseResult<bool> {
        Ok(entity_ops::delete::<E>(self, id).await?)
    }
}

/// Soft delete, for a model declared `#[entity(soft_delete)]`; for any other, `soft_delete`
/// and `restore` are refused with [`TypeqlError::NotSoftDeletable`].
impl<E> RepositoryTransactionSoftDelete<E, TypeqlDb> for TypeqlTransaction
where
    E: TypeqlEntity + Clone + Send + Sync,
    E::Id: OwnedField + Send + Sync,
{
    async fn soft_delete(&mut self, id: &E::Id) -> DatabaseResult<bool> {
        Ok(entity_ops::soft_delete::<E>(self, id, Utc::now()).await?)
    }

    async fn restore(&mut self, id: &E::Id) -> DatabaseResult<bool> {
        Ok(entity_ops::restore::<E>(self, id).await?)
    }

    async fn find_with_deleted(&mut self, id: &E::Id) -> DatabaseResult<Option<E>> {
        Ok(entity_ops::find::<E>(self, id, Deleted::Included).await?)
    }

    async fn purge(&mut self, id: &E::Id) -> DatabaseResult<bool> {
        Ok(entity_ops::delete::<E>(self, id).await?)
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;

    /// A transaction that refuses every query as `refusal` makes it.
    struct Refusing(fn() -> TypeqlError);

    #[async_trait]
    impl BackendTransaction for Refusing {
        async fn query(&mut self, _query: &Query) -> TypeqlResult<Answer> {
            Err((self.0)())
        }

        async fn commit(self: Box<Self>) -> TypeqlResult<()> {
            Ok(())
        }

        async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
            Ok(())
        }
    }

    fn refusing(refusal: fn() -> TypeqlError) -> TypeqlTransaction {
        TypeqlTransaction::new(Box::new(Refusing(refusal)), TransactionKind::Write)
    }

    #[tokio::test]
    async fn a_binding_that_is_no_identifier_never_reaches_the_backend() {
        let tx = refusing(|| TypeqlError::from_server_codes(["STC2"], "never reached"));
        let query = Query::new("match $p isa person;").bind(
            "a; delete $p",
            fundamental_core::model::typeql::Value::Integer(1),
        );
        let refused = tx.query(&query).await.expect_err("refused");
        assert!(
            matches!(&refused, TypeqlError::InvalidBinding { name } if name == "a; delete $p"),
            "{refused:?}"
        );
        assert!(!tx.conflicted());
    }

    #[tokio::test]
    async fn a_comparison_of_two_literals_never_reaches_the_backend() {
        let tx = refusing(|| TypeqlError::from_server_codes(["STC2"], "never reached"));
        let refused = tx
            .query(&Query::new("match 1 == 0;"))
            .await
            .expect_err("refused");
        assert!(
            matches!(&refused, TypeqlError::InvalidQuery { reason } if reason.starts_with("`1 == 0` compares two constants")),
            "{refused:?}"
        );
        assert!(!tx.conflicted());
    }

    #[tokio::test]
    async fn a_conflicting_query_marks_the_transaction() {
        let tx = refusing(|| TypeqlError::from_server_codes(["STC2"], "conflict"));
        assert!(tx.query(&Query::new("match $p isa person;")).await.is_err());
        assert!(tx.conflicted());
        assert_eq!(tx.kind(), TransactionKind::Write);
    }

    #[tokio::test]
    async fn any_other_refusal_leaves_it_unmarked() {
        let tx = refusing(|| TypeqlError::from_server_codes(["CNT9"], "taken"));
        assert!(tx.query(&Query::new("match $p isa person;")).await.is_err());
        assert!(!tx.conflicted());
        tx.rollback().await.expect("rolled back");
    }
}
