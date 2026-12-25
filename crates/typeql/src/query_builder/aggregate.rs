//! [`Aggregate`]: one value reduced from everything a typed query matches.

use std::future::{Future, IntoFuture};
use std::marker::PhantomData;
use std::pin::Pin;

use fundamental_core::model::typeql::query::Reduced;
use tracing::instrument;

use super::plan::{Plan, Reduce};
use super::query_scope::QueryScope;
use super::reduced::reduced;
use crate::{Query, TypeqlError, TypeqlResult};

/// One value reduced from every answer of a typed query: a count, a sum, a mean.
///
/// Made by [`EntityQuery::count`](crate::EntityQuery::count) and
/// [`EntityQuery::aggregate`](crate::EntityQuery::aggregate). Awaiting it runs the query, in
/// one `reduce` stage, and answers the value: the query's sort, offset and limit do not apply.
///
/// ```no_run
/// # use fundamental_macros::Entity;
/// # use fundamental_typeql::{TypeqlError, TypeqlPool};
/// # #[derive(Entity)]
/// # struct Person { #[entity(id)] id: String, age: Option<u8> }
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let people = pool.repository::<Person>();
/// let adults: u64 = people.query().filter(|p| p.age.gte(18)).count().await?;
/// let mean: Option<f64> = people.query().aggregate(|p| p.age.mean()).await?;
/// # let _ = (adults, mean);
/// # Ok(())
/// # }
/// ```
#[must_use = "an aggregate is computed when it is awaited"]
pub struct Aggregate<'t, V> {
    scope: QueryScope<'t>,
    plan: Plan,
    reduce: Reduce,
    /// `fn() -> V`, so the value's type cannot change the aggregate's auto traits.
    answer: PhantomData<fn() -> V>,
}

impl<'t, V: Reduced> Aggregate<'t, V> {
    /// The aggregate `reduce` of what `plan` matches, run in `scope`.
    pub(crate) const fn new(scope: QueryScope<'t>, plan: Plan, reduce: Reduce) -> Self {
        Self {
            scope,
            plan,
            reduce,
            answer: PhantomData,
        }
    }

    /// The one TypeQL query this aggregate runs, with its bound values.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidModel`] when a label of the model is one TypeQL cannot name.
    pub fn to_query(&self) -> TypeqlResult<Query> {
        self.plan.reduce(&self.reduce)
    }

    /// Runs the query and answers the reduced value.
    ///
    /// # Errors
    /// [`TypeqlError::Decode`] or [`TypeqlError::UnexpectedAnswer`] when the answer is not the
    /// value promised, or the backend's error.
    #[instrument(level = "debug", skip_all, fields(op = "query.aggregate", entity = self.plan.entity()))]
    pub async fn get(&self) -> TypeqlResult<V> {
        let rows = self.scope.rows(&self.to_query()?).await?;
        let row = rows.first().ok_or(TypeqlError::UnexpectedAnswer {
            expected: "one row holding the reduced value",
        })?;
        reduced(row, &self.reduce, self.plan.entity())
    }
}

impl<'t, V: Reduced + 't> IntoFuture for Aggregate<'t, V> {
    type Output = TypeqlResult<V>;
    type IntoFuture = Pin<Box<dyn Future<Output = TypeqlResult<V>> + Send + 't>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move { self.get().await })
    }
}

impl<V> std::fmt::Debug for Aggregate<'_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Aggregate")
            .field("entity", &self.plan.entity())
            .field("scope", &self.scope.name())
            .finish_non_exhaustive()
    }
}
