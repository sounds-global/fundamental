//! [`GroupedAggregate`]: one reduced value for each group of a typed query's answers.

use std::marker::PhantomData;

use fundamental_core::model::typeql::query::{Aggregated, Predicate, Reduced};
use tracing::{debug, instrument};

use super::plan::{Plan, Reduce};
use super::query_scope::QueryScope;
use super::reduced::{ReadKey, key, reduced};
use crate::{Query, TypeqlResult};

/// A value reduced for each group of a typed query's answers, read as `(key, value)` pairs in
/// the order of their keys.
///
/// Made by [`Grouped::count`](crate::Grouped::count) and
/// [`Grouped::aggregate`](crate::Grouped::aggregate). It lowers to one query: the match, a
/// `reduce … groupby`, and for a [`having`](Self::having) a second `match` on the reduced
/// value.
///
/// ```no_run
/// # use fundamental_macros::Entity;
/// # use fundamental_typeql::{TypeqlError, TypeqlPool};
/// # #[derive(Entity)]
/// # struct Person { #[entity(id)] id: String, city: String, age: Option<u8> }
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let people = pool.repository::<Person>();
/// let crowded: Vec<(String, u64)> = people
///     .query()
///     .group_by(|p| &p.city)
///     .count()
///     .having(|people| people.gte(100))
///     .all()
///     .await?;
/// let oldest: Vec<(String, Option<u8>)> =
///     people.query().group_by(|p| &p.city).aggregate(|p| p.age.max()).all().await?;
/// # let _ = (crowded, oldest);
/// # Ok(())
/// # }
/// ```
#[must_use = "a grouped aggregate is computed by `all`"]
pub struct GroupedAggregate<'t, K, V> {
    scope: QueryScope<'t>,
    plan: Plan,
    reduce: Reduce,
    read_key: ReadKey<K>,
    /// `fn() -> V`, so the value's type cannot change the aggregate's auto traits.
    answer: PhantomData<fn() -> V>,
}

impl<'t, K, V: Reduced> GroupedAggregate<'t, K, V> {
    /// The aggregate `reduce` of the groups of what `plan` matches, run in `scope`.
    pub(crate) const fn new(
        scope: QueryScope<'t>,
        plan: Plan,
        reduce: Reduce,
        read_key: ReadKey<K>,
    ) -> Self {
        Self {
            scope,
            plan,
            reduce,
            read_key,
            answer: PhantomData,
        }
    }

    /// Keeps only the groups whose reduced value meets `condition`. A second `having` adds
    /// to the first.
    ///
    /// A group whose reduction is `None`, as the mean of no values is, meets no comparison.
    pub fn having(mut self, condition: impl FnOnce(&Aggregated<V>) -> Predicate) -> Self {
        let condition = condition(&Aggregated::new());
        self.reduce.having = Some(match self.reduce.having.take() {
            Some(first) => first & condition,
            None => condition,
        });
        self
    }

    /// The one TypeQL query this aggregate runs, with its bound values.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidModel`](crate::TypeqlError::InvalidModel) when a label of the
    /// model is one TypeQL cannot name.
    pub fn to_query(&self) -> TypeqlResult<Query> {
        self.plan.reduce(&self.reduce)
    }

    /// Runs the query and answers each group's key and reduced value, the least key first.
    ///
    /// # Errors
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) or
    /// [`TypeqlError::UnexpectedAnswer`](crate::TypeqlError::UnexpectedAnswer) when an answer
    /// is not what was promised, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "query.grouped", entity = self.plan.entity()))]
    pub async fn all(&self) -> TypeqlResult<Vec<(K, V)>> {
        let rows = self.scope.rows(&self.to_query()?).await?;
        debug!(groups = rows.len(), "grouped aggregate answered");
        let entity = self.plan.entity();
        rows.iter()
            .map(|row| {
                let group = key(row, &self.reduce, self.read_key, entity)?;
                Ok((group, reduced(row, &self.reduce, entity)?))
            })
            .collect()
    }
}

impl<K, V> std::fmt::Debug for GroupedAggregate<'_, K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroupedAggregate")
            .field("entity", &self.plan.entity())
            .field("scope", &self.scope.name())
            .finish_non_exhaustive()
    }
}
