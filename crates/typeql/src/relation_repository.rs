//! [`TypeqlRelationRepository`]: typed storage of one relation.

use std::marker::PhantomData;

use fundamental_core::model::typeql::{KeyIdentity, OwnedField, PlayerIdentity, RoleHandle};
use fundamental_core::model::{TypeqlRelation, TypeqlSubtypes};
use tracing::instrument;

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
            relation: PhantomData,
        }
    }

    /// A repository whose operations all run inside `tx`.
    pub(crate) const fn within(tx: &'t TypeqlTransaction) -> Self {
        Self {
            scope: Scope::Transaction(tx),
            relation: PhantomData,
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
        let id = id.to_value();
        self.reading(async |tx| relation_ops::find::<R>(tx, &id).await)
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
        let id = id.to_value();
        self.reading(async |tx| relation_ops::exists::<R>(tx, &id).await)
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
        self.reading(async |tx| relation_ops::find_by_players::<R>(tx, players.pairs()).await)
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
        let id = id.to_value();
        self.reading(async |tx| relation_ops::of_player::<R>(tx, role, &id).await)
            .await
    }

    /// Reads every stored relation, in no promised order.
    ///
    /// # Errors
    /// [`Decode`](crate::TypeqlError::Decode) when what is stored is not the model, or the
    /// backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "all", relation = R::TYPE.label))]
    pub async fn all(&self) -> TypeqlResult<Vec<R>> {
        self.reading(async |tx| relation_ops::all::<R>(tx).await)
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
        self.reading(async |tx| relation_ops::all_as::<R, S>(tx).await)
            .await
    }

    /// How many relations are stored.
    ///
    /// # Errors
    /// The backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "count", relation = R::TYPE.label))]
    pub async fn count(&self) -> TypeqlResult<u64> {
        self.reading(async |tx| relation_ops::count::<R>(tx).await)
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
    /// [`NotFound`](crate::TypeqlError::NotFound) when no such relation is stored, otherwise
    /// as [`insert`](Self::insert).
    #[instrument(level = "debug", skip_all, fields(op = "update", relation = R::TYPE.label))]
    pub async fn update(&self, relation: &R) -> TypeqlResult<()> {
        self.writing(async |tx| relation_ops::update(tx, relation).await)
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
