//! [`TypeqlRelationRepository`]: typed storage of one relation.

use std::marker::PhantomData;

use chrono::{DateTime, Utc};
#[cfg(feature = "encryption")]
use fundamental_core::model::TypeqlDb;
#[cfg(feature = "encryption")]
use fundamental_core::model::typeql::Transition;
use fundamental_core::model::typeql::{KeyIdentity, OwnedField, PlayerIdentity, RoleHandle};
use fundamental_core::model::{TypeqlRelation, TypeqlSubtypes};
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
use crate::{RelationPlayers, TypeqlPool, TypeqlResult, TypeqlTransaction, relation_ops};

/// Stores and reads the relation `R`.
///
/// From [`TypeqlPool::relations`], each operation runs in a transaction of its own: a read in
/// a read transaction, a write in a write transaction that is run again on a conflict. From
/// [`TypeqlTransaction::relations`], every operation joins that transaction, and nothing is
/// stored until it commits.
///
/// # Players
///
/// A relation model holds the id of each entity that plays one of its roles. Writing it
/// matches every player by that id and links it; a player that is not stored refuses the
/// write with [`PlayerNotFound`](crate::TypeqlError::PlayerNotFound), naming the role. A
/// relation with no player at all is refused with
/// [`NoPlayers`](crate::TypeqlError::NoPlayers): TypeDB removes one at commit.
///
/// How many players a role takes is checked by TypeDB when the transaction commits, as a
/// [`Cardinality`](crate::TypeqlError::Cardinality). So is what deleting an entity leaves
/// behind: the entity is taken out of every role it plays, a relation left with no player
/// disappears, and a relation left without a required player refuses the commit.
///
/// # Identity
///
/// A relation with a `#[relation(id)]` field is addressed by that key: [`find`](Self::find),
/// [`exists`](Self::exists), [`delete`](Self::delete), which take the type of that field and
/// do not compile for a relation with none. Several may have the same players.
///
/// A relation with none is identified by its players, all of them: storing a second one with
/// exactly the same players is refused with
/// [`DuplicateRelation`](crate::TypeqlError::DuplicateRelation), and it is addressed by
/// [`RelationPlayers`]: [`find_by_players`](Self::find_by_players),
/// [`delete_by_players`](Self::delete_by_players), which do not compile for a relation with a
/// key. Two transactions that store the same players at once are not told apart, and both
/// commit.
///
/// # Roles
///
/// A role is named as the model's field that declares it, on the struct of the model's roles
/// a closure is handed: `of_player(|roles| roles.employee, &id)`. The id is of the type that
/// field holds, so a role the relation does not have and an id of another type do not compile.
/// A subtype names the roles it inherits the same way.
///
/// [`update`](Self::update) and [`remove`](Self::remove) take the relation itself and address
/// it by whichever identity it has.
///
/// Only instances of exactly `R`'s type are read, not those of its subtypes:
/// [`all_as`](Self::all_as) reads those too, each as the variant of its exact type. Every value
/// is bound to its query, never written into it.
///
/// # Soft delete
///
/// A relation declared `#[relation(soft_delete)]` owns one more attribute,
/// `<label>-deleted-at`, which no field of it holds: [`soft_delete`](Self::soft_delete) and
/// [`soft_delete_by_players`](Self::soft_delete_by_players) set it to the moment of the call,
/// by this process's clock, in UTC, and [`restore`](Self::restore) and
/// [`restore_by_players`](Self::restore_by_players) take it away. A deleted relation stays
/// stored and still holds its identity: its key, or without one its players, so storing
/// another with them is refused as before.
///
/// Every read leaves out a deleted relation, and a relation any of whose players is a
/// soft-deleted entity, whether the relation is soft-deletable or not: so does
/// [`update`](Self::update), which does not find one.
/// [`with_deleted`](Self::with_deleted) gives a repository that sees them all, and
/// [`only_deleted`](Self::only_deleted) one that sees only the relations deleted themselves.
/// [`delete`](Self::delete), [`delete_by_players`](Self::delete_by_players) and
/// [`remove`](Self::remove) stay removals, of a deleted relation as of any other.
///
/// ```no_run
/// # use fundamental_macros::{Entity, Relation};
/// # use fundamental_typeql::{RelationPlayers, TypeqlError, TypeqlPool};
/// # #[derive(Entity)]
/// # #[entity(plays(Employment::employee))]
/// # struct Person { #[entity(id)] id: String }
/// # #[derive(Entity)]
/// # #[entity(plays(Employment::employer))]
/// # struct Company { #[entity(id)] id: String }
/// #[derive(Relation, Debug, PartialEq)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
///     #[relation(role(Company))]
///     employer: String,
///     since: i64,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let employments = pool.relations::<Employment>();
/// let mut employment = Employment {
///     employee: "ada".to_owned(),
///     employer: "acme".to_owned(),
///     since: 1843,
/// };
/// employments.insert(&employment).await?;
///
/// let of_ada = employments.of_player(|roles| roles.employee, &"ada".to_owned()).await?;
/// assert_eq!(of_ada, [Employment { employee: "ada".to_owned(), employer: "acme".to_owned(), since: 1843 }]);
///
/// employment.since = 1844;
/// employments.update(&employment).await?;
/// let players = RelationPlayers::of(&employment);
/// assert_eq!(employments.find_by_players(&players).await?, Some(employment));
/// assert!(employments.delete_by_players(&players).await?);
/// # Ok(())
/// # }
/// ```
pub struct TypeqlRelationRepository<'t, R> {
    scope: Scope<'t>,
    /// Which soft-deleted relations its reads see.
    deleted: Deleted,
    /// `fn() -> R`, so the relation's type cannot change the repository's auto traits.
    relation: PhantomData<fn() -> R>,
}

/// Where a repository's operations run.
enum Scope<'t> {
    /// Each in a transaction of its own.
    Pool(TypeqlPool),
    /// All in this one.
    Transaction(&'t TypeqlTransaction),
}

impl<'t, R: TypeqlRelation> TypeqlRelationRepository<'t, R> {
    /// A repository whose operations each run in a transaction of `pool`.
    pub(crate) const fn on(pool: TypeqlPool) -> TypeqlRelationRepository<'static, R> {
        TypeqlRelationRepository {
            scope: Scope::Pool(pool),
            deleted: Deleted::Hidden,
            relation: PhantomData,
        }
    }

    /// A repository whose operations all run inside `tx`.
    pub(crate) const fn within(tx: &'t TypeqlTransaction) -> Self {
        Self {
            scope: Scope::Transaction(tx),
            deleted: Deleted::Hidden,
            relation: PhantomData,
        }
    }

    /// A repository in this one's place that sees the soft-deleted relations `deleted` says.
    fn seeing(&self, deleted: Deleted) -> Self {
        let scope = match &self.scope {
            Scope::Pool(pool) => Scope::Pool(pool.clone()),
            Scope::Transaction(tx) => Scope::Transaction(tx),
        };
        Self {
            scope,
            deleted,
            relation: PhantomData,
        }
    }

    /// A repository like this one that reads the soft-deleted relations too, and those a
    /// soft-deleted entity plays in.
    #[must_use]
    pub fn with_deleted(&self) -> Self {
        self.seeing(Deleted::Included)
    }

    /// A repository like this one that reads the relations that are soft-deleted themselves
    /// and no other. Each read is refused with
    /// [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable) for a relation that is not
    /// declared `soft_delete`.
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

    /// Stores `relation` as a new instance, linking every player it names.
    ///
    /// # Errors
    /// [`PlayerNotFound`](crate::TypeqlError::PlayerNotFound) when a player is not stored,
    /// [`NoPlayers`](crate::TypeqlError::NoPlayers) when it names none,
    /// [`DuplicateRelation`](crate::TypeqlError::DuplicateRelation) when it has no key and one
    /// with exactly its players is stored,
    /// [`UniqueViolation`](crate::TypeqlError::UniqueViolation) when its key or a unique value
    /// is taken, [`ValueConstraint`](crate::TypeqlError::ValueConstraint) when a value breaks
    /// its constraint, or the backend's error. Too few or too many players in a role is a
    /// [`Cardinality`](crate::TypeqlError::Cardinality) when the transaction commits.
    #[instrument(level = "debug", skip_all, fields(op = "insert", relation = R::TYPE.label))]
    pub async fn insert(&self, relation: &R) -> TypeqlResult<()> {
        self.writing(async |tx| relation_ops::insert(tx, relation).await)
            .await
    }

    /// Stores every one of `relations`, all or none: in one transaction.
    ///
    /// # Errors
    /// As [`insert`](Self::insert), for the first relation refused.
    #[instrument(level = "debug", skip_all, fields(op = "insert_many", relation = R::TYPE.label, count = relations.len()))]
    pub async fn insert_many(&self, relations: &[R]) -> TypeqlResult<()> {
        self.writing(async |tx| {
            for relation in relations {
                relation_ops::insert(tx, relation).await?;
            }
            Ok(())
        })
        .await
    }

    /// Reads the relation keyed `id`, or `None` when none is stored.
    ///
    /// # Errors
    /// [`Decode`](crate::TypeqlError::Decode) when what is stored is not the model, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "find", relation = R::TYPE.label))]
    pub async fn find(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<Option<R>>
    where
        R::Identity: KeyIdentity,
    {
        let (id, deleted) = (id.to_value(), self.deleted);
        self.reading(async |tx| relation_ops::find::<R>(tx, &id, deleted).await)
            .await
    }

    /// Reads the relation keyed `id`, soft-deleted or not, or `None` when none is stored.
    ///
    /// # Errors
    /// As [`find`](Self::find).
    #[instrument(level = "debug", skip_all, fields(op = "find_with_deleted", relation = R::TYPE.label))]
    pub async fn find_with_deleted(
        &self,
        id: &<R::Identity as KeyIdentity>::Id,
    ) -> TypeqlResult<Option<R>>
    where
        R::Identity: KeyIdentity,
    {
        let id = id.to_value();
        self.reading(async |tx| relation_ops::find::<R>(tx, &id, Deleted::Included).await)
            .await
    }

    /// Whether a relation keyed `id` is stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "exists", relation = R::TYPE.label))]
    pub async fn exists(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        let (id, deleted) = (id.to_value(), self.deleted);
        self.reading(async |tx| relation_ops::exists::<R>(tx, &id, deleted).await)
            .await
    }

    /// Reads the relation whose players are exactly `players`, or `None` when none is stored.
    ///
    /// # Errors
    /// [`NoPlayers`](crate::TypeqlError::NoPlayers) when `players` is empty,
    /// [`Decode`](crate::TypeqlError::Decode) when what is stored is not the model, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "find_by_players", relation = R::TYPE.label))]
    pub async fn find_by_players(&self, players: &RelationPlayers<R>) -> TypeqlResult<Option<R>>
    where
        R::Identity: PlayerIdentity,
    {
        let deleted = self.deleted;
        self.reading(async |tx| {
            relation_ops::find_by_players::<R>(tx, players.pairs(), deleted).await
        })
        .await
    }

    /// Reads every relation in which the entity with `id` plays the role `role` picks of the
    /// model's, in no promised order.
    ///
    /// # Errors
    /// [`Decode`](crate::TypeqlError::Decode) when what is stored is not the model, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "of_player", relation = R::TYPE.label))]
    pub async fn of_player<Id: OwnedField>(
        &self,
        role: impl FnOnce(&R::Roles) -> RoleHandle<Id>,
        id: &Id,
    ) -> TypeqlResult<Vec<R>> {
        let role = role(&R::Roles::default()).player().role;
        let (id, deleted) = (id.to_value(), self.deleted);
        self.reading(async |tx| relation_ops::of_player::<R>(tx, (role, &id), deleted).await)
            .await
    }

    /// Reads every stored relation, in no promised order.
    ///
    /// # Errors
    /// [`Decode`](crate::TypeqlError::Decode) when what is stored is not the model, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "all", relation = R::TYPE.label))]
    pub async fn all(&self) -> TypeqlResult<Vec<R>> {
        let deleted = self.deleted;
        self.reading(async |tx| relation_ops::all::<R>(tx, deleted).await)
            .await
    }

    /// Reads every stored relation of `R`'s type and of its subtypes, each as the variant of
    /// `S` its exact type is, in no promised order.
    ///
    /// # Errors
    /// [`Decode`](crate::TypeqlError::Decode) when an instance is of a type no variant of `S`
    /// lists, or what is stored is not the variant's model; or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "all_as", relation = R::TYPE.label))]
    pub async fn all_as<S: TypeqlSubtypes<Of = R>>(&self) -> TypeqlResult<Vec<S>> {
        let deleted = self.deleted;
        self.reading(async |tx| relation_ops::all_as::<R, S>(tx, deleted).await)
            .await
    }

    /// How many relations are stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "count", relation = R::TYPE.label))]
    pub async fn count(&self) -> TypeqlResult<u64> {
        let deleted = self.deleted;
        self.reading(async |tx| relation_ops::count::<R>(tx, deleted).await)
            .await
    }

    /// Replaces what the stored relation owns with what `relation` owns.
    ///
    /// A relation with a key is found by it, and its players are replaced with `relation`'s
    /// too. A relation with none is found by `relation`'s players, which are its identity and
    /// so never change: to give it other players, [`remove`](Self::remove) it and
    /// [`insert`](Self::insert) another.
    ///
    /// # Errors
    /// [`NotFound`](crate::TypeqlError::NotFound) when no such relation this repository reads
    /// is stored, otherwise as [`insert`](Self::insert).
    #[instrument(level = "debug", skip_all, fields(op = "update", relation = R::TYPE.label))]
    pub async fn update(&self, relation: &R) -> TypeqlResult<()> {
        let deleted = self.deleted;
        self.writing(async |tx| relation_ops::update(tx, relation, deleted).await)
            .await
    }

    /// Marks the relation keyed `id` as deleted now, by this process's clock, without removing
    /// it. `true` when this call deleted it; `false` when none is stored, or it was deleted
    /// already.
    ///
    /// # Errors
    /// [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable) when `R` is not declared
    /// `soft_delete`, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete", relation = R::TYPE.label))]
    pub async fn soft_delete(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        self.soft_delete_at(id, Utc::now()).await
    }

    /// As [`soft_delete`](Self::soft_delete), deleted at `at`: for a caller that holds the
    /// moment already, and for a test.
    ///
    /// # Errors
    /// As [`soft_delete`](Self::soft_delete).
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete_at", relation = R::TYPE.label, %at))]
    pub async fn soft_delete_at(
        &self,
        id: &<R::Identity as KeyIdentity>::Id,
        at: DateTime<Utc>,
    ) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        let id = id.to_value();
        self.writing(async |tx| relation_ops::soft_delete::<R>(tx, &id, at).await)
            .await
    }

    /// Marks the relation whose players are exactly `players` as deleted now, without removing
    /// it. `true` when this call deleted it.
    ///
    /// # Errors
    /// As [`soft_delete`](Self::soft_delete), and
    /// [`NoPlayers`](crate::TypeqlError::NoPlayers) when `players` is empty.
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete_by_players", relation = R::TYPE.label))]
    pub async fn soft_delete_by_players(&self, players: &RelationPlayers<R>) -> TypeqlResult<bool>
    where
        R::Identity: PlayerIdentity,
    {
        self.soft_delete_by_players_at(players, Utc::now()).await
    }

    /// As [`soft_delete_by_players`](Self::soft_delete_by_players), deleted at `at`.
    ///
    /// # Errors
    /// As [`soft_delete_by_players`](Self::soft_delete_by_players).
    #[instrument(level = "debug", skip_all, fields(op = "soft_delete_by_players_at", relation = R::TYPE.label, %at))]
    pub async fn soft_delete_by_players_at(
        &self,
        players: &RelationPlayers<R>,
        at: DateTime<Utc>,
    ) -> TypeqlResult<bool>
    where
        R::Identity: PlayerIdentity,
    {
        self.writing(async |tx| {
            relation_ops::soft_delete_by_players::<R>(tx, players.pairs(), at).await
        })
        .await
    }

    /// Makes the soft-deleted relation keyed `id` live again. `true` when one is stored,
    /// deleted or not.
    ///
    /// # Errors
    /// As [`soft_delete`](Self::soft_delete).
    #[instrument(level = "debug", skip_all, fields(op = "restore", relation = R::TYPE.label))]
    pub async fn restore(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        let id = id.to_value();
        self.writing(async |tx| relation_ops::restore::<R>(tx, &id).await)
            .await
    }

    /// Makes the soft-deleted relation whose players are exactly `players` live again. `true`
    /// when one is stored, deleted or not.
    ///
    /// # Errors
    /// As [`soft_delete_by_players`](Self::soft_delete_by_players).
    #[instrument(level = "debug", skip_all, fields(op = "restore_by_players", relation = R::TYPE.label))]
    pub async fn restore_by_players(&self, players: &RelationPlayers<R>) -> TypeqlResult<bool>
    where
        R::Identity: PlayerIdentity,
    {
        self.writing(async |tx| relation_ops::restore_by_players::<R>(tx, players.pairs()).await)
            .await
    }

    /// Removes the relation keyed `id` for good, soft-deleted or not: [`delete`](Self::delete),
    /// under the name it has beside a soft delete. `true` when one was stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "purge", relation = R::TYPE.label))]
    pub async fn purge(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        let id = id.to_value();
        self.writing(async |tx| relation_ops::delete::<R>(tx, &id).await)
            .await
    }

    /// Removes the relation whose players are exactly `players` for good, soft-deleted or not:
    /// [`delete_by_players`](Self::delete_by_players), under the name it has beside a soft
    /// delete. `true` when one was stored.
    ///
    /// # Errors
    /// As [`delete_by_players`](Self::delete_by_players).
    #[instrument(level = "debug", skip_all, fields(op = "purge_by_players", relation = R::TYPE.label))]
    pub async fn purge_by_players(&self, players: &RelationPlayers<R>) -> TypeqlResult<bool>
    where
        R::Identity: PlayerIdentity,
    {
        self.writing(async |tx| relation_ops::delete_by_players::<R>(tx, players.pairs()).await)
            .await
    }

    /// Removes the relation keyed `id`. `true` when one was stored. Its players stay.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "delete", relation = R::TYPE.label))]
    pub async fn delete(&self, id: &<R::Identity as KeyIdentity>::Id) -> TypeqlResult<bool>
    where
        R::Identity: KeyIdentity,
    {
        let id = id.to_value();
        self.writing(async |tx| relation_ops::delete::<R>(tx, &id).await)
            .await
    }

    /// Removes the relation whose players are exactly `players`. `true` when one was stored.
    /// Its players stay.
    ///
    /// # Errors
    /// As [`find_by_players`](Self::find_by_players), without the decoding.
    #[instrument(level = "debug", skip_all, fields(op = "delete_by_players", relation = R::TYPE.label))]
    pub async fn delete_by_players(&self, players: &RelationPlayers<R>) -> TypeqlResult<bool>
    where
        R::Identity: PlayerIdentity,
    {
        self.writing(async |tx| relation_ops::delete_by_players::<R>(tx, players.pairs()).await)
            .await
    }

    /// Removes the stored relation `relation` is: the one of its key, or without a key the one
    /// of exactly its players. `true` when one was stored. Its players stay.
    ///
    /// # Errors
    /// [`NoPlayers`](crate::TypeqlError::NoPlayers) when `relation` names no player, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "remove", relation = R::TYPE.label))]
    pub async fn remove(&self, relation: &R) -> TypeqlResult<bool> {
        self.writing(async |tx| relation_ops::remove(tx, relation).await)
            .await
    }
}

#[cfg(feature = "encryption")]
impl<R: TypeqlRelation> TypeqlRelationRepository<'_, R> {
    /// How many stored relations hold at least one encrypted value that is **stale**: not
    /// under its field's key id at the version the key manager holds as that key's current
    /// one. As [`TypeqlRepository::stale`](crate::TypeqlRepository::stale): answered from the
    /// envelopes' headers, soft-deleted relations counted, and only instances of exactly
    /// `R`'s type.
    ///
    /// # Errors
    /// [`NoKeyManager`](crate::TypeqlError::NoKeyManager) when `R` has an encrypted field and
    /// the pool no key manager, [`Sealed`](crate::TypeqlError::Sealed) when the manager does
    /// not hold the key a field names, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stale", relation = R::TYPE.label))]
    pub async fn stale(&self) -> TypeqlResult<u64> {
        self.reading(async |tx| {
            Resealing::of(R::TYPE.label, R::each_sealed_field, tx.sealer())?
                .stale(tx)
                .await
        })
        .await
    }

    /// Seals every [stale](Self::stale) value of the stored relations again, under its
    /// field's key id at that key's current version, and reports what it did. As
    /// [`TypeqlRepository::reseal`](crate::TypeqlRepository::reseal): in batches, safe to stop
    /// and to run again, and safe beside the application's own writes. A relation with an
    /// encrypted field has a `#[relation(id)]`, which a batch is ordered and a rewrite
    /// addressed by.
    ///
    /// # Errors
    /// [`ResealInTransaction`](crate::TypeqlError::ResealInTransaction) on a transaction's
    /// repository; otherwise as [`stale`](Self::stale). The batches committed before an error
    /// stay committed.
    #[instrument(level = "debug", skip_all, fields(op = "reseal", relation = R::TYPE.label))]
    pub async fn reseal(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        let Scope::Pool(pool) = &self.scope else {
            return Err(TypeqlError::ResealInTransaction {
                entity: R::TYPE.label,
            });
        };
        Resealing::of(R::TYPE.label, R::each_sealed_field, pool.sealer())?
            .reseal(pool, options)
            .await
    }

    /// How many stored relations still hold plain text under a field that is being encrypted
    /// in place (`#[relation(sealing)]`). As
    /// [`TypeqlRepository::stored_plain`](crate::TypeqlRepository::stored_plain).
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stored_plain", relation = R::TYPE.label))]
    pub async fn stored_plain(&self) -> TypeqlResult<u64> {
        self.pending(Transition::Sealing).await
    }

    /// Seals every value the stored relations still hold as plain text under a field that is
    /// being encrypted in place, and reports what it did. As
    /// [`TypeqlRepository::seal_stored`](crate::TypeqlRepository::seal_stored): in batches,
    /// safe to stop and to run again, and safe beside the application's own writes.
    ///
    /// # Errors
    /// [`ConvertInTransaction`](crate::TypeqlError::ConvertInTransaction) on a transaction's
    /// repository; [`NoKeyManager`](crate::TypeqlError::NoKeyManager) when `R` has such a
    /// field and the pool no key manager; [`Sealed`](crate::TypeqlError::Sealed) when the
    /// manager does not hold a field's key; or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "seal_stored", relation = R::TYPE.label))]
    pub async fn seal_stored(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        self.convert(Transition::Sealing, options).await
    }

    /// How many stored relations still hold ciphertext under a field that is being decrypted
    /// in place (`#[relation(unsealing)]`). As
    /// [`TypeqlRepository::stored_sealed`](crate::TypeqlRepository::stored_sealed).
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "stored_sealed", relation = R::TYPE.label))]
    pub async fn stored_sealed(&self) -> TypeqlResult<u64> {
        self.pending(Transition::Unsealing).await
    }

    /// Opens every envelope the stored relations still hold under a field that is being
    /// decrypted in place, stores its plain text in its place, and reports what it did. As
    /// [`TypeqlRepository::open_stored`](crate::TypeqlRepository::open_stored).
    ///
    /// # Errors
    /// As [`seal_stored`](Self::seal_stored), except that no one key is asked for: each
    /// envelope names its own.
    #[instrument(level = "debug", skip_all, fields(op = "open_stored", relation = R::TYPE.label))]
    pub async fn open_stored(&self, options: &ResealOptions) -> TypeqlResult<ResealReport> {
        self.convert(Transition::Unsealing, options).await
    }

    /// How many stored relations hold a value still to convert `way`.
    async fn pending(&self, way: Transition) -> TypeqlResult<u64> {
        self.reading(async |tx| {
            Converting::of(R::TYPE.label, R::each_field_in_transition, way)?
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
                entity: R::TYPE.label,
            });
        };
        Converting::of(R::TYPE.label, R::each_field_in_transition, way)?
            .convert(pool, options)
            .await
    }
}

#[cfg(feature = "encryption")]
impl<R> RepositoryReseal<R, TypeqlDb> for TypeqlRelationRepository<'_, R>
where
    R: TypeqlRelation + Send + Sync,
{
    async fn stale(&self) -> DatabaseResult<u64> {
        Self::stale(self).await.map_err(Into::into)
    }

    async fn reseal(&self, options: &ResealOptions) -> DatabaseResult<ResealReport> {
        Self::reseal(self, options).await.map_err(Into::into)
    }
}

impl<R: TypeqlRelation> std::fmt::Debug for TypeqlRelationRepository<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scope = match self.scope {
            Scope::Pool(_) => "pool",
            Scope::Transaction(_) => "transaction",
        };
        f.debug_struct("TypeqlRelationRepository")
            .field("relation", &R::TYPE.label)
            .field("scope", &scope)
            .finish()
    }
}
