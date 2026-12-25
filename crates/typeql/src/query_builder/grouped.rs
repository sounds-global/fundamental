//! [`Grouped`]: a typed query's answers, grouped by one field.

use std::marker::PhantomData;

use fundamental_core::model::typeql::query::{Reduced, Reducer};

use super::plan::{Owned, Plan, Reduce};
use super::query_scope::QueryScope;
use super::reduced::{ReadKey, reducing};
use super::{GroupedAggregate, Selection};

/// The answers of a typed query grouped by one field, waiting for what to reduce each group
/// to.
///
/// Made by [`EntityQuery::group_by`](crate::EntityQuery::group_by). `K` is what a group's key
/// is read as: the field's type, or an `Option` of it for an optional field, whose instances
/// with no value form one group.
#[must_use = "a grouping answers nothing until `count` or `aggregate` reduces its groups"]
pub struct Grouped<'t, S, K> {
    scope: QueryScope<'t>,
    plan: Plan,
    key: Owned,
    read_key: ReadKey<K>,
    /// `fn() -> S`, so the selection cannot change the grouping's auto traits.
    selected: PhantomData<fn() -> S>,
}

impl<'t, S: Selection, K> Grouped<'t, S, K> {
    /// The grouping by `key` of what `plan` matches, run in `scope`.
    pub(crate) const fn new(
        scope: QueryScope<'t>,
        plan: Plan,
        key: Owned,
        read_key: ReadKey<K>,
    ) -> Self {
        Self {
            scope,
            plan,
            key,
            read_key,
            selected: PhantomData,
        }
    }

    fn reduce(&self) -> Reduce {
        Reduce {
            key: Some(self.key.clone()),
            ..Reduce::default()
        }
    }

    /// How many answers each group holds.
    pub fn count(self) -> GroupedAggregate<'t, K, u64> {
        let reduce = self.reduce();
        GroupedAggregate::new(self.scope, self.plan, reduce, self.read_key)
    }

    /// Each group reduced as `reducer` says: `|p| p.age.mean()`.
    pub fn aggregate<V: Reduced>(
        self,
        reducer: impl FnOnce(&S::Handles) -> Reducer<V>,
    ) -> GroupedAggregate<'t, K, V> {
        let reduce = reducing(self.reduce(), reducer(&S::handles()));
        GroupedAggregate::new(self.scope, self.plan, reduce, self.read_key)
    }
}

impl<S, K> std::fmt::Debug for Grouped<'_, S, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grouped")
            .field("entity", &self.plan.entity())
            .field("by", &self.key.attribute)
            .field("scope", &self.scope.name())
            .finish_non_exhaustive()
    }
}
