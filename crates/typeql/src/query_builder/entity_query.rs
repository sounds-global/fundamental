//! [`EntityQuery`]: a typed query rooted at one entity.

use std::marker::PhantomData;

use fundamental_core::model::TypeqlSubtypes;
use fundamental_core::model::typeql::RolePlayer;
use fundamental_core::model::typeql::query::{
    FieldHandle, GroupKey, Predicate, Queryable, Reduced, Reducer, SortKey, Traversal,
};
use tracing::{debug, instrument};

use super::instances::{parts, selections, typed_instances};
use super::plan::{Owned, Part, Plan, Reduce};
use super::query_scope::QueryScope;
use super::reduced::reducing;
use super::{Aggregate, Grouped, Join, Selection};
use crate::deleted::Deleted;
use crate::{Query, TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction};

/// A typed query of one entity: filtered, ordered and paged by its model's fields, which the
/// compiler checks.
///
/// Made by [`TypeqlRepository::query`](crate::TypeqlRepository::query). Each method takes a
/// closure that is handed the model's field handle, so a field that does not exist, a value
/// of another type or an order on a type that has none does not compile.
///
/// ```no_run
/// # use std::collections::BTreeSet;
/// # use fundamental_macros::{Entity, Relation};
/// # use fundamental_typeql::{TypeqlError, TypeqlPool};
/// #[derive(Entity)]
/// #[entity(plays(Employment::employee as employments))]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
///     nickname: Option<String>,
///     tags: BTreeSet<String>,
///     age: Option<u8>,
/// }
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employer))]
/// struct Company {
///     #[entity(id)]
///     id: String,
///     name: String,
/// }
///
/// #[derive(Relation)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
///     #[relation(role(Company))]
///     employer: String,
///     since: i64,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let people = pool.repository::<Person>();
/// let adults: Vec<Person> = people
///     .query()
///     .filter(|p| p.age.gte(18) & p.name.starts_with("A"))
///     .filter(|p| p.employments().any(|e| e.since.gt(2020)))
///     .filter(|p| p.nickname.is_none() | !p.tags.contains("x"))
///     .sort_by(|p| p.name.asc())
///     .limit(20)
///     .offset(40)
///     .all()
///     .await?;
///
/// // Each person with each of their employments and its employer.
/// let employed: Vec<(Person, Employment, Company)> = people
///     .query()
///     .with(|p| p.employments())
///     .with(|(_, employment)| employment.employer())
///     .filter(|(_, _, company)| company.name.eq("Acme"))
///     .all()
///     .await?;
/// # let _ = (adults, employed);
/// # Ok(())
/// # }
/// ```
///
/// # One query, every value bound
///
/// Whatever is asked lowers to one TypeQL query, which [`to_query`](Self::to_query) shows:
/// a `match` of the conditions, then `sort`, `offset` and `limit`, then a second `match` that
/// reads what each answer owns. Every value is bound to a variable and travels beside the
/// text. The same query always lowers to the same text.
///
/// # Subtypes are matched
///
/// The root is matched with `isa`, so instances of the entity type's subtypes are answers
/// too, where [`TypeqlRepository`](crate::TypeqlRepository)'s own reads match `isa!`, the
/// exact type. [`all`](Self::all) reads an answer as the root's model: a subtype owns what
/// its supertype does, and what it owns beside is left out. [`all_as`](Self::all_as) reads
/// each answer as the variant of a `#[derive(Subtypes)]` enum its exact type is, whole.
///
/// A subtype's handle has what it inherits: `|post| post.title.eq("Notes")` names a field of
/// the supertype `post` embeds, as `|post| post.content.title` does.
///
/// # Soft-deleted instances are left out
///
/// A query leaves out every soft-deleted instance: of the root, of what a filter traverses
/// to and of what is joined, and with a relation's players the relation itself, so a deleted
/// entity is reached through nothing. Counts, aggregates and groups are of what is left.
/// [`with_deleted`](Self::with_deleted) reads everything, and
/// [`only_deleted`](Self::only_deleted) the deleted instances of the root alone.
///
/// A subtype that is soft-deletable where the root is not is not left out of a query rooted
/// above it: declare `soft_delete` on the supertype a query starts from.
///
/// # Conditions bind nothing for what follows
///
/// TypeQL asks that a variable used after an `or` is bound in every branch, and keeps a
/// variable of a `not` inside it. A condition here cannot break either rule: the only
/// variables it can name are the query's selected instances, bound before any condition, and
/// those a traversal's `any` introduces, which are named afresh at each use and visible only
/// inside it.
#[must_use = "a query runs when `all`, `first`, `count` or an aggregate is awaited"]
pub struct EntityQuery<'t, S> {
    scope: QueryScope<'t>,
    plan: Plan,
    /// `fn() -> S`, so the selection cannot change the query's auto traits.
    selected: PhantomData<fn() -> S>,
}

impl<'t, E: Queryable> EntityQuery<'t, (E,)> {
    /// The query of every `E` a read of `deleted` sees, run in a read transaction of `pool`.
    pub(crate) const fn on(pool: TypeqlPool, deleted: Deleted) -> Self {
        let plan = Plan::new(E::LABEL, E::SOFT_DELETE, deleted);
        Self::of(QueryScope::Pool(pool), plan)
    }

    /// The query of every `E` a read of `deleted` sees, run inside `tx`.
    pub(crate) const fn within(tx: &'t TypeqlTransaction, deleted: Deleted) -> Self {
        let plan = Plan::new(E::LABEL, E::SOFT_DELETE, deleted);
        Self::of(QueryScope::Transaction(tx), plan)
    }

    /// Runs the query and reads every answer as the variant of `A` its exact type is: an
    /// instance of a subtype of `E` as that subtype's model, with everything it owns.
    ///
    /// ```no_run
    /// # use fundamental_macros::{Entity, Subtypes};
    /// # use fundamental_typeql::{TypeqlError, TypeqlPool};
    /// #[derive(Entity)]
    /// #[entity(abstract)]
    /// struct Content {
    ///     #[entity(id)]
    ///     id: String,
    ///     title: String,
    /// }
    ///
    /// #[derive(Entity)]
    /// struct Post {
    ///     #[entity(sub)]
    ///     content: Content,
    ///     body: String,
    /// }
    ///
    /// #[derive(Entity)]
    /// struct Page {
    ///     #[entity(sub)]
    ///     content: Content,
    ///     slug: String,
    /// }
    ///
    /// #[derive(Subtypes)]
    /// #[subtypes(of = Content)]
    /// enum AnyContent {
    ///     Post(Post),
    ///     Page(Page),
    /// }
    ///
    /// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
    /// let notes: Vec<AnyContent> = pool
    ///     .repository::<Content>()
    ///     .query()
    ///     .filter(|content| content.title.starts_with("Notes"))
    ///     .sort_by(|content| content.title.asc())
    ///     .all_as()
    ///     .await?;
    /// # let _ = notes;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) when an answer is of a type no
    /// variant of `A` lists, or what is stored is not the variant's model; or the backend's
    /// error.
    #[instrument(level = "debug", skip_all, fields(op = "query.all_as", entity = self.plan.entity()))]
    pub async fn all_as<A: TypeqlSubtypes<Of = E>>(&self) -> TypeqlResult<Vec<A>> {
        let mut plan = self.plan.clone();
        plan.typed();
        let mut players: Vec<RolePlayer> = Vec::new();
        for player in A::PLAYERS.iter().flat_map(|players| players.iter()) {
            if !players.contains(player) {
                players.push(*player);
            }
        }
        let parts: Vec<_> = std::iter::once(Part {
            slot: 0,
            player: None,
        })
        .chain(players.into_iter().map(|player| Part {
            slot: 0,
            player: Some(player),
        }))
        .collect();
        let rows = self.scope.rows(&plan.read(&parts)?).await?;
        typed_instances(&rows, &parts)?
            .into_iter()
            .map(|(label, players, owned)| {
                let owned = self.scope.sealer().opening(owned);
                A::from_parts(&label, players, owned)
                    .map_err(|refusal| TypeqlError::decode(E::LABEL, refusal))
            })
            .collect()
    }
}

impl<'t, S: Selection> EntityQuery<'t, S> {
    const fn of(scope: QueryScope<'t>, plan: Plan) -> Self {
        Self {
            scope,
            plan,
            selected: PhantomData,
        }
    }

    /// Keeps only the answers that meet `condition`. A second `filter` adds to the first.
    ///
    /// Conditions combine with `&`, `|` (TypeQL's `or`) and `!` (TypeQL's `not`).
    pub fn filter(mut self, condition: impl FnOnce(&S::Handles) -> Predicate) -> Self {
        self.plan.filter(condition(&S::handles()));
        self
    }

    /// Orders the answers by `key`: `|p| p.name.asc()`. A second `sort_by` breaks the ties of
    /// the first.
    ///
    /// TypeDB's sort is stable and compares strings byte for byte. An answer with no value of
    /// an optional field comes first when ascending.
    pub fn sort_by(mut self, key: impl FnOnce(&S::Handles) -> SortKey) -> Self {
        self.plan.sort_by(key(&S::handles()));
        self
    }

    /// Reads the soft-deleted instances too: of the root, and of everything a filter or a
    /// join reaches, with the relations a deleted entity plays in.
    pub const fn with_deleted(mut self) -> Self {
        self.plan.see(Deleted::Included);
        self
    }

    /// Reads only the soft-deleted instances of the root. What a filter or a join reaches
    /// from them is read whole, deleted or not: a deleted entity's relations are otherwise
    /// hidden with it.
    ///
    /// Running the query is refused with
    /// [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable) when the root's model is not
    /// declared `soft_delete`.
    pub const fn only_deleted(mut self) -> Self {
        self.plan.see(Deleted::Only);
        self
    }

    /// Answers at most `answers`.
    pub const fn limit(mut self, answers: u64) -> Self {
        self.plan.limit(answers);
        self
    }

    /// Skips the first `answers`.
    pub const fn offset(mut self, answers: u64) -> Self {
        self.plan.offset(answers);
        self
    }

    /// Joins what `reach` leads to: each answer becomes one for every instance reached, and
    /// holds that instance's model last.
    ///
    /// An entity with no instance to reach has no answer. To keep it, filter with
    /// [`Traversal::any`] instead of joining.
    pub fn with<H>(
        mut self,
        reach: impl for<'h> FnOnce(&'h S::Handles) -> Traversal<'h, H>,
    ) -> EntityQuery<'t, S::Joined>
    where
        H: FieldHandle,
        S: Join<H::Model>,
    {
        self.plan.join(reach(&S::handles()).into_var());
        EntityQuery::of(self.scope, self.plan)
    }

    /// The one TypeQL query [`all`](Self::all) runs, with its bound values.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidModel`](crate::TypeqlError::InvalidModel) when a label of the
    /// model is one TypeQL cannot name.
    pub fn to_query(&self) -> TypeqlResult<Query> {
        self.plan.read(&parts(&S::players()))
    }

    /// Runs the query and reads every answer.
    ///
    /// # Errors
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) when what is stored is not the
    /// model, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "query.all", entity = self.plan.entity()))]
    pub async fn all(&self) -> TypeqlResult<Vec<S::Output>> {
        self.answers(&self.plan).await
    }

    /// Runs the query for its first answer, or `None` when it has none.
    ///
    /// # Errors
    /// As [`all`](Self::all).
    #[instrument(level = "debug", skip_all, fields(op = "query.first", entity = self.plan.entity()))]
    pub async fn first(&self) -> TypeqlResult<Option<S::Output>> {
        let mut plan = self.plan.clone();
        plan.limit(1);
        Ok(self.answers(&plan).await?.into_iter().next())
    }

    /// Runs `plan` and reads its answers.
    async fn answers(&self, plan: &Plan) -> TypeqlResult<Vec<S::Output>> {
        let parts = parts(&S::players());
        let rows = self.scope.rows(&plan.read(&parts)?).await?;
        let read = selections(&rows, &parts, plan.slots())?;
        debug!(
            rows = rows.len(),
            answers = read.len(),
            "typed query answered"
        );
        let sealer = self.scope.sealer();
        read.into_iter()
            .map(|instances| {
                let mut opening = instances
                    .into_iter()
                    .map(|(players, owned)| (players, sealer.opening(owned)));
                S::from_instances(&mut opening)
            })
            .collect()
    }

    /// How many answers the query has. Its sort, offset and limit do not apply.
    pub fn count(&self) -> Aggregate<'t, u64> {
        Aggregate::new(self.scope.clone(), self.plan.clone(), Reduce::default())
    }

    /// One value reduced from every answer, as `reducer` says: `|p| p.age.mean()`. The
    /// query's sort, offset and limit do not apply.
    pub fn aggregate<V: Reduced>(
        &self,
        reducer: impl FnOnce(&S::Handles) -> Reducer<V>,
    ) -> Aggregate<'t, V> {
        let reduce = reducing(Reduce::default(), reducer(&S::handles()));
        Aggregate::new(self.scope.clone(), self.plan.clone(), reduce)
    }

    /// Groups the answers by a field: `|p| &p.city`. The query's sort, offset and limit do not
    /// apply.
    pub fn group_by<G: GroupKey>(
        &self,
        key: impl for<'h> FnOnce(&'h S::Handles) -> &'h G,
    ) -> Grouped<'t, S, G::Key> {
        let handles = S::handles();
        let field = key(&handles);
        let key = Owned {
            owner: field.owner().clone(),
            attribute: field.attribute(),
            optional: G::OPTIONAL,
        };
        Grouped::new(self.scope.clone(), self.plan.clone(), key, G::key)
    }
}

impl<S> std::fmt::Debug for EntityQuery<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntityQuery")
            .field("entity", &self.plan.entity())
            .field("scope", &self.scope.name())
            .finish_non_exhaustive()
    }
}
