//! [`TypeqlRepository`]: typed storage of one entity.

use std::marker::PhantomData;

use fundamental_core::model::TypeqlEntity;
use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::typeql::query::Queryable;
use tracing::instrument;

use crate::{EntityQuery, TypeqlPool, TypeqlResult, TypeqlTransaction, entity_ops};

/// Stores and reads the entity `E` by its key.
///
/// From [`TypeqlPool::repository`], each operation runs in a transaction of its own: a read
/// in a read transaction, a write in a write transaction that is run again on a conflict.
/// From [`TypeqlTransaction::repository`], every operation joins that transaction, and
/// nothing is stored until it commits.
///
/// Only instances of exactly `E`'s type are read, not those of its subtypes. Every value is
/// bound to its query, never written into it.
pub struct TypeqlRepository<'t, E> {
    scope: Scope<'t>,
    /// `fn() -> E`, so the entity's type cannot change the repository's auto traits.
    entity: PhantomData<fn() -> E>,
}

/// Where a repository's operations run.
enum Scope<'t> {
    /// Each in a transaction of its own.
    Pool(TypeqlPool),
    /// All in this one.
    Transaction(&'t TypeqlTransaction),
}

impl<'t, E> TypeqlRepository<'t, E>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    /// A repository whose operations each run in a transaction of `pool`.
    pub(crate) const fn on(pool: TypeqlPool) -> TypeqlRepository<'static, E> {
        TypeqlRepository {
            scope: Scope::Pool(pool),
            entity: PhantomData,
        }
    }

    /// A repository whose operations all run inside `tx`.
    pub(crate) const fn within(tx: &'t TypeqlTransaction) -> Self {
        Self {
            scope: Scope::Transaction(tx),
            entity: PhantomData,
        }
    }

    /// Runs a read: inside the repository's transaction, or in a read transaction of its own.
    async fn reading<T>(
        &self,
        work: impl AsyncFnOnce(&TypeqlTransaction) -> TypeqlResult<T>,
    ) -> TypeqlResult<T> {
        match &self.scope {
            Scope::Transaction(tx) => work(tx).await,
            Scope::Pool(pool) => pool.read(work).await,
        }
    }

    /// Runs a write: inside the repository's transaction, or in a write transaction of its
    /// own, run again on a conflict.
    async fn writing<T>(
        &self,
        work: impl AsyncFnOnce(&TypeqlTransaction) -> TypeqlResult<T> + Clone,
    ) -> TypeqlResult<T> {
        match &self.scope {
            Scope::Transaction(tx) => work(tx).await,
            Scope::Pool(pool) => pool.transaction(work).await,
        }
    }

    /// Stores `entity` as a new instance.
    ///
    /// # Errors
    /// [`TypeqlError::UniqueViolation`](crate::TypeqlError::UniqueViolation) when its key or a
    /// unique value is taken, [`TypeqlError::ValueConstraint`](crate::TypeqlError::ValueConstraint)
    /// when a value breaks its constraint, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "insert", entity = E::TYPE.label))]
    pub async fn insert(&self, entity: &E) -> TypeqlResult<()> {
        self.writing(async |tx| entity_ops::insert(tx, entity).await)
            .await
    }

    /// Stores every one of `entities`, all or none: in one transaction.
    ///
    /// # Errors
    /// As [`insert`](Self::insert), for the first entity refused.
    #[instrument(level = "debug", skip_all, fields(op = "insert_many", entity = E::TYPE.label, count = entities.len()))]
    pub async fn insert_many(&self, entities: &[E]) -> TypeqlResult<()> {
        self.writing(async |tx| {
            for entity in entities {
                entity_ops::insert(tx, entity).await?;
            }
            Ok(())
        })
        .await
    }

    /// Reads the entity keyed `id`, or `None` when none is stored.
    ///
    /// # Errors
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) when what is stored is not the
    /// model, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "find", entity = E::TYPE.label))]
    pub async fn find(&self, id: &E::Id) -> TypeqlResult<Option<E>> {
        self.reading(async |tx| entity_ops::find::<E>(tx, id).await)
            .await
    }

    /// Whether an entity keyed `id` is stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "exists", entity = E::TYPE.label))]
    pub async fn exists(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.reading(async |tx| entity_ops::exists::<E>(tx, id).await)
            .await
    }

    /// Replaces what the stored entity of `entity`'s key owns with what `entity` owns.
    ///
    /// # Errors
    /// [`TypeqlError::NotFound`](crate::TypeqlError::NotFound) when no entity has that key,
    /// otherwise as [`insert`](Self::insert).
    #[instrument(level = "debug", skip_all, fields(op = "update", entity = E::TYPE.label))]
    pub async fn update(&self, entity: &E) -> TypeqlResult<()> {
        self.writing(async |tx| entity_ops::update(tx, entity).await)
            .await
    }

    /// Removes the entity keyed `id`. `true` when one was stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "delete", entity = E::TYPE.label))]
    pub async fn delete(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.writing(async |tx| entity_ops::delete::<E>(tx, id).await)
            .await
    }

    /// Reads every stored entity, in no promised order.
    ///
    /// # Errors
    /// As [`find`](Self::find).
    #[instrument(level = "debug", skip_all, fields(op = "all", entity = E::TYPE.label))]
    pub async fn all(&self) -> TypeqlResult<Vec<E>> {
        self.reading(async |tx| entity_ops::all::<E>(tx).await)
            .await
    }

    /// How many entities are stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "count", entity = E::TYPE.label))]
    pub async fn count(&self) -> TypeqlResult<u64> {
        self.reading(async |tx| entity_ops::count::<E>(tx).await)
            .await
    }
}

impl<'t, E: Queryable> TypeqlRepository<'t, E> {
    /// A typed query of `E`, run where this repository's reads run: filtered, ordered, joined
    /// and reduced by the model's fields. See [`EntityQuery`].
    ///
    /// Unlike the repository's own reads, it matches instances of `E`'s subtypes too.
    pub fn query(&self) -> EntityQuery<'t, (E,)> {
        match &self.scope {
            Scope::Pool(pool) => EntityQuery::on(pool.clone()),
            Scope::Transaction(tx) => EntityQuery::within(tx),
        }
    }
}

impl<E: TypeqlEntity> std::fmt::Debug for TypeqlRepository<'_, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scope = match self.scope {
            Scope::Pool(_) => "pool",
            Scope::Transaction(_) => "transaction",
        };
        f.debug_struct("TypeqlRepository")
            .field("entity", &E::TYPE.label)
            .field("scope", &scope)
            .finish()
    }
}
