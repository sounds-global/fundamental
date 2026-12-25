//! [`TypeqlRepository`]: typed storage of one entity.

use std::marker::PhantomData;

use chrono::{DateTime, Utc};
#[cfg(feature = "encryption")]
use fundamental_core::model::TypeqlDb;
use fundamental_core::model::TypeqlEntity;
use fundamental_core::model::typeql::OwnedField;
#[cfg(feature = "encryption")]
use fundamental_core::model::typeql::Transition;
use fundamental_core::model::typeql::query::Queryable;
#[cfg(feature = "encryption")]
use fundamental_db::{DatabaseResult, RepositoryReseal, ResealOptions, ResealReport};
use tracing::instrument;

#[cfg(feature = "encryption")]
use crate::TypeqlError;
#[cfg(feature = "encryption")]
use crate::convert_ops::Converting;
use crate::deleted::Deleted;
#[cfg(feature = "encryption")]
use crate::reseal_ops::Resealing;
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
///
/// # Soft delete
///
/// A model declared `#[entity(soft_delete)]` owns one more attribute, `<label>-deleted-at`,
/// which no field of it holds. [`soft_delete`](Self::soft_delete) sets it to the moment of the
/// call, by this process's clock, in UTC; [`restore`](Self::restore) takes it away. An entity
/// that owns it is deleted: it stays stored, with everything it owns and every relation it
/// plays in, and it still holds its key and its unique values, so inserting another under
/// them is a [`UniqueViolation`](crate::TypeqlError::UniqueViolation).
///
/// Every read leaves the deleted out: [`find`](Self::find), [`exists`](Self::exists),
/// [`all`](Self::all), [`count`](Self::count), [`query`](Self::query), and an
/// [`update`](Self::update), which does not find one. [`with_deleted`](Self::with_deleted)
/// gives a repository that sees them too, and [`only_deleted`](Self::only_deleted) one that
/// sees nothing else. [`delete`](Self::delete) stays a removal, of a deleted entity as of any
/// other; [`purge`](Self::purge) is its name beside a soft delete.
///
/// ```no_run
/// # use fundamental_macros::Entity;
/// # use fundamental_typeql::{TypeqlError, TypeqlPool};
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(soft_delete)]
/// struct Draft {
///     #[entity(id)]
///     id: String,
///     title: String,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let drafts = pool.repository::<Draft>();
/// let id = "notes".to_owned();
/// assert!(drafts.soft_delete(&id).await?);
/// assert_eq!(drafts.find(&id).await?, None);
/// assert!(drafts.find_with_deleted(&id).await?.is_some());
/// assert_eq!(drafts.only_deleted().count().await?, 1);
/// assert!(drafts.restore(&id).await?);
/// # Ok(())
/// # }
/// ```
pub struct TypeqlRepository<'t, E> {
    scope: Scope<'t>,
    /// Which soft-deleted entities its reads see.
    deleted: Deleted,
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
            deleted: Deleted::Hidden,
            entity: PhantomData,
        }
    }

    /// A repository whose operations all run inside `tx`.
    pub(crate) const fn within(tx: &'t TypeqlTransaction) -> Self {
        Self {
            scope: Scope::Transaction(tx),
            deleted: Deleted::Hidden,
            entity: PhantomData,
        }
    }

    /// A repository in this one's place that sees the soft-deleted entities `deleted` says.
    fn seeing(&self, deleted: Deleted) -> Self {
        let scope = match &self.scope {
            Scope::Pool(pool) => Scope::Pool(pool.clone()),
            Scope::Transaction(tx) => Scope::Transaction(tx),
        };
        Self {
            scope,
            deleted,
            entity: PhantomData,
        }
    }

    /// A repository like this one that reads the soft-deleted entities too. A model that is
    /// not soft-deletable has none, and reads as before.
    #[must_use]
    pub fn with_deleted(&self) -> Self {
        self.seeing(Deleted::Included)
    }

    /// A repository like this one that reads the soft-deleted entities and no other. Each read
    /// is refused with [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable) for a model
    /// that is not declared `soft_delete`.
    #[must_use]
    pub fn only_deleted(&self) -> Self {
        self.seeing(Deleted::Only)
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
        let deleted = self.deleted;
        self.reading(async |tx| entity_ops::find::<E>(tx, id, deleted).await)
            .await
    }

    /// Reads the entity keyed `id`, soft-deleted or not, or `None` when none is stored.
    ///
    /// # Errors
    /// As [`find`](Self::find).
    #[instrument(level = "debug", skip_all, fields(op = "find_with_deleted", entity = E::TYPE.label))]
    pub async fn find_with_deleted(&self, id: &E::Id) -> TypeqlResult<Option<E>> {
        self.reading(async |tx| entity_ops::find::<E>(tx, id, Deleted::Included).await)
            .await
    }

    /// Whether an entity keyed `id` is stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "exists", entity = E::TYPE.label))]
    pub async fn exists(&self, id: &E::Id) -> TypeqlResult<bool> {
        let deleted = self.deleted;
        self.reading(async |tx| entity_ops::exists::<E>(tx, id, deleted).await)
            .await
    }

    /// Replaces what the stored entity of `entity`'s key owns with what `entity` owns. A
    /// soft-deleted entity stays deleted.
    ///
    /// # Errors
    /// [`TypeqlError::NotFound`](crate::TypeqlError::NotFound) when no entity this repository
    /// reads has that key, otherwise as [`insert`](Self::insert).
    #[instrument(level = "debug", skip_all, fields(op = "update", entity = E::TYPE.label))]
    pub async fn update(&self, entity: &E) -> TypeqlResult<()> {
        let deleted = self.deleted;
        self.writing(async |tx| entity_ops::update(tx, entity, deleted).await)
            .await
    }

    /// Removes the entity keyed `id`, soft-deleted or not. `true` when one was stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "delete", entity = E::TYPE.label))]
    pub async fn delete(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.writing(async |tx| entity_ops::delete::<E>(tx, id).await)
            .await
    }

    /// Removes the entity keyed `id` for good, soft-deleted or not: [`delete`](Self::delete),
    /// under the name it has beside a soft delete. `true` when one was stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "purge", entity = E::TYPE.label))]
    pub async fn purge(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.writing(async |tx| entity_ops::delete::<E>(tx, id).await)
            .await
    }

    /// Marks the entity keyed `id` as deleted now, by this process's clock, without removing
    /// it. `true` when this call deleted it; `false` when none is stored, or it was deleted
    /// already.
    ///
    /// # Errors
    /// [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable) when `E` is not declared
    /// `soft_delete`, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete", entity = E::TYPE.label))]
    pub async fn soft_delete(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.soft_delete_at(id, Utc::now()).await
    }

    /// As [`soft_delete`](Self::soft_delete), deleted at `at`: for a caller that holds the
    /// moment already, and for a test.
    ///
    /// # Errors
    /// As [`soft_delete`](Self::soft_delete).
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete_at", entity = E::TYPE.label, %at))]
    pub async fn soft_delete_at(&self, id: &E::Id, at: DateTime<Utc>) -> TypeqlResult<bool> {
        self.writing(async |tx| entity_ops::soft_delete::<E>(tx, id, at).await)
            .await
    }

    /// Makes the soft-deleted entity keyed `id` live again. `true` when one is stored, deleted
    /// or not.
    ///
    /// # Errors
    /// As [`soft_delete`](Self::soft_delete).
    #[instrument(level = "debug", skip_all, fields(op = "restore", entity = E::TYPE.label))]
    pub async fn restore(&self, id: &E::Id) -> TypeqlResult<bool> {
        self.writing(async |tx| entity_ops::restore::<E>(tx, id).await)
            .await
    }

    /// Reads every stored entity, in no promised order.
    ///
    /// # Errors
    /// As [`find`](Self::find).
    #[instrument(level = "debug", skip_all, fields(op = "all", entity = E::TYPE.label))]
    pub async fn all(&self) -> TypeqlResult<Vec<E>> {
        let deleted = self.deleted;
        self.reading(async |tx| entity_ops::all::<E>(tx, deleted).await)
            .await
    }

    /// How many entities are stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "count", entity = E::TYPE.label))]
    pub async fn count(&self) -> TypeqlResult<u64> {
        let deleted = self.deleted;
        self.reading(async |tx| entity_ops::count::<E>(tx, deleted).await)
            .await
    }
}

impl<'t, E: Queryable> TypeqlRepository<'t, E> {
    /// A typed query of `E`, run where this repository's reads run: filtered, ordered, joined
    /// and reduced by the model's fields. See [`EntityQuery`].
    ///
    /// Unlike the repository's own reads, it matches instances of `E`'s subtypes too. It sees
    /// the soft-deleted instances this repository does, and
    /// [`with_deleted`](EntityQuery::with_deleted) or
    /// [`only_deleted`](EntityQuery::only_deleted) on the query says otherwise.
    pub fn query(&self) -> EntityQuery<'t, (E,)> {
        match &self.scope {
            Scope::Pool(pool) => EntityQuery::on(pool.clone(), self.deleted),
            Scope::Transaction(tx) => EntityQuery::within(tx, self.deleted),
        }
    }
}

#[cfg(feature = "encryption")]
impl<E> TypeqlRepository<'_, E>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    /// How many stored entities hold at least one encrypted value that is **stale**: not
    /// under its field's key id at the version the key manager holds as that key's current
    /// one. Zero means no entity of this type needs an older version, or a key no field names
    /// any more.
    ///
    /// The server answers it from the envelopes' headers: nothing is decrypted and no value
    /// leaves it. Soft-deleted entities are counted, whatever this repository's reads see,
    /// and, as with every read of a repository, only instances of exactly `E`'s type: a
    /// subtype's instances are counted by the subtype's repository, inherited fields included.
    ///
    /// # Errors
    /// [`NoKeyManager`](crate::TypeqlError::NoKeyManager) when `E` has an encrypted field and
    /// the pool no key manager, [`Sealed`](crate::TypeqlError::Sealed) when the manager does
    /// not hold the key a field names, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stale", entity = E::TYPE.label))]
    pub async fn stale(&self) -> TypeqlResult<u64> {
        self.reading(async |tx| {
            Resealing::of(E::TYPE.label, E::each_sealed_field, tx.sealer())?
                .stale(tx)
                .await
        })
        .await
    }

    /// Seals every [stale](Self::stale) value of the stored entities again, under its field's
    /// key id at that key's current version, and reports what it did.
    ///
    /// Each value is opened with the held key its envelope names, sealed for the same entity
    /// and field, and stored in place of the old envelope. The run goes a field at a time, in
    /// the order of the entities' keys, [`batch_size`](ResealOptions::with_batch_size) values
    /// a batch: one read transaction to find a batch, one write transaction to store it. It
    /// can be stopped at any batch and run again, and a run that finds nothing stale writes
    /// nothing. Soft-deleted entities are resealed too; a subtype's instances are resealed by
    /// the subtype's repository.
    ///
    /// It is safe beside the application's own writes. A rewrite replaces an envelope only
    /// if it is still the one that was read, inside its write transaction: a value another
    /// transaction changed first is left to that write, which sealed it under the current key
    /// itself, and is counted as [`skipped`](ResealReport::skipped). A batch that conflicts
    /// with a concurrent commit is run again on what is stored by then.
    ///
    /// A value whose envelope names a key or a version the manager does not hold is counted
    /// under [`not_held`](ResealReport::not_held) and left as it is, as is one that does not
    /// open; neither stops the run.
    ///
    /// ```no_run
    /// # use fundamental_core::secrets::SecretString;
    /// # use fundamental_db::ResealOptions;
    /// # use fundamental_macros::Entity;
    /// # use fundamental_typeql::{TypeqlError, TypeqlPool};
    /// #[derive(Entity)]
    /// struct Patient {
    ///     #[entity(id)]
    ///     id: String,
    ///     #[entity(encrypted = "pii")]
    ///     diagnosis: SecretString,
    /// }
    ///
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let patients = pool.repository::<Patient>();
    /// let report = patients.reseal(&ResealOptions::new().with_batch_size(200)).await?;
    /// if report.is_clean() && patients.stale().await? == 0 {
    ///     // No patient needs an older version of `pii` any more.
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// [`ResealInTransaction`](crate::TypeqlError::ResealInTransaction) on a transaction's
    /// repository; otherwise as [`stale`](Self::stale). The batches committed before an error
    /// stay committed.
    #[instrument(level = "debug", skip_all, fields(op = "reseal", entity = E::TYPE.label))]
    pub async fn reseal(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        let Scope::Pool(pool) = &self.scope else {
            return Err(TypeqlError::ResealInTransaction {
                entity: E::TYPE.label,
            });
        };
        Resealing::of(E::TYPE.label, E::each_sealed_field, pool.sealer())?
            .reseal(pool, options)
            .await
    }

    /// How many stored entities still hold **plain text** under a field that is being
    /// encrypted in place (`#[entity(sealing)]`): what [`seal_stored`](Self::seal_stored) has
    /// left to do. Zero means every value under those fields is ciphertext, and the migration
    /// that makes them ordinary encrypted fields will be accepted.
    ///
    /// The server answers it by how each value starts, as it does where the marker of an
    /// encrypted field is in force: nothing is decrypted, no value leaves it and no key is
    /// needed. Soft-deleted entities are counted, and only instances of exactly `E`'s type: a
    /// subtype's are counted by the subtype's repository, inherited fields included.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stored_plain", entity = E::TYPE.label))]
    pub async fn stored_plain(&self) -> TypeqlResult<u64> {
        self.pending(Transition::Sealing).await
    }

    /// Seals every value the stored entities still hold as plain text under a field that is
    /// being encrypted in place (`#[entity(sealing)]`), and reports what it did.
    ///
    /// Each plain value is sealed for its entity and field under the field's key, and stored
    /// in place of the text. The run goes as [`reseal`](Self::reseal) does: a field at a time,
    /// in the order of the entities' keys, one read transaction to find a batch and one write
    /// transaction to store it. A value that is an envelope already is never read, so the run
    /// can be stopped at any batch and run again, and a run that finds nothing plain writes
    /// nothing.
    ///
    /// It is safe beside the application's writes: a rewrite replaces a value only if it is
    /// still the text that was read, and a value another transaction changed first is left to
    /// that write and counted as [`skipped`](ResealReport::skipped). Code that declares the
    /// field `sealing` writes ciphertext, so nothing is left behind it. Code that still
    /// declares it a plain `String` writes plain text, which this run may already have passed:
    /// [`stored_plain`](Self::stored_plain) then stays above zero, and the migration that
    /// finishes the conversion is refused until a later run has sealed it.
    ///
    /// ```no_run
    /// # use fundamental_core::secrets::SecretString;
    /// # use fundamental_db::ResealOptions;
    /// # use fundamental_macros::Entity;
    /// # use fundamental_typeql::{TypeqlError, TypeqlPool};
    /// #[derive(Entity)]
    /// struct Patient {
    ///     #[entity(id)]
    ///     id: String,
    ///     // Was `diagnosis: String`.
    ///     #[entity(encrypted = "pii", sealing)]
    ///     diagnosis: SecretString,
    /// }
    ///
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let patients = pool.repository::<Patient>();
    /// let report = patients.seal_stored(&ResealOptions::new()).await?;
    /// if report.is_clean() && patients.stored_plain().await? == 0 {
    ///     // Every diagnosis is ciphertext: `sealing` can go.
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// [`ConvertInTransaction`](crate::TypeqlError::ConvertInTransaction) on a transaction's
    /// repository; [`NoKeyManager`](crate::TypeqlError::NoKeyManager) when `E` has such a
    /// field and the pool no key manager; [`Sealed`](crate::TypeqlError::Sealed) when the
    /// manager does not hold a field's key; or the backend's error. The batches committed
    /// before an error stay committed.
    #[instrument(level = "debug", skip_all, fields(op = "seal_stored", entity = E::TYPE.label))]
    pub async fn seal_stored(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        self.convert(Transition::Sealing, options).await
    }

    /// How many stored entities still hold **ciphertext** under a field that is being
    /// decrypted in place (`#[entity(unsealing)]`): what [`open_stored`](Self::open_stored)
    /// has left to do. Zero means every value under those fields is plain text, and the
    /// migration that makes them ordinary plain fields will be accepted. Counted as
    /// [`stored_plain`](Self::stored_plain) is.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stored_sealed", entity = E::TYPE.label))]
    pub async fn stored_sealed(&self) -> TypeqlResult<u64> {
        self.pending(Transition::Unsealing).await
    }

    /// Opens every envelope the stored entities still hold under a field that is being
    /// decrypted in place (`#[entity(unsealing)]`), stores its plain text in its place, and
    /// reports what it did.
    ///
    /// Each envelope is opened with the held key it names, for its entity and field. The run
    /// goes as [`seal_stored`](Self::seal_stored) does, is as safe to stop, to run again and
    /// to run beside the application's writes, and reads no value that is plain already. An
    /// envelope whose key is not held is counted under
    /// [`not_held`](ResealReport::not_held) and left as it is, as is one that does not open;
    /// neither stops the run.
    ///
    /// Code that declares the field `unsealing` writes plain text. Code that still declares
    /// it encrypted writes envelopes, which this run may already have passed:
    /// [`stored_sealed`](Self::stored_sealed) then stays above zero, and the migration that
    /// finishes the conversion is refused until a later run has opened them.
    ///
    /// # Errors
    /// As [`seal_stored`](Self::seal_stored), except that no one key is asked for: each
    /// envelope names its own.
    #[instrument(level = "debug", skip_all, fields(op = "open_stored", entity = E::TYPE.label))]
    pub async fn open_stored(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        self.convert(Transition::Unsealing, options).await
    }

    /// How many stored entities hold a value still to convert `way`.
    async fn pending(&self, way: Transition) -> TypeqlResult<u64> {
        self.reading(async |tx| {
            Converting::of(E::TYPE.label, E::each_field_in_transition, way)?
                .pending(tx)
                .await
        })
        .await
    }

    /// Converts the stored values of the fields in transition `way`.
    async fn convert(
        &self,
        way: Transition,
        options: &ResealOptions,
    ) -> TypeqlResult<ResealReport> {
        let Scope::Pool(pool) = &self.scope else {
            return Err(TypeqlError::ConvertInTransaction {
                entity: E::TYPE.label,
            });
        };
        Converting::of(E::TYPE.label, E::each_field_in_transition, way)?
            .convert(pool, options)
            .await
    }
}

#[cfg(feature = "encryption")]
impl<E> RepositoryReseal<E, TypeqlDb> for TypeqlRepository<'_, E>
where
    E: TypeqlEntity + Send + Sync,
    E::Id: OwnedField,
{
    async fn stale(&self) -> DatabaseResult<u64> {
        Self::stale(self).await.map_err(Into::into)
    }

    async fn reseal(&self, options: &ResealOptions) -> DatabaseResult<ResealReport> {
        Self::reseal(self, options).await.map_err(Into::into)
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
