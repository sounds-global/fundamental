//! A typed query orders and sorts only by a field whose type has an order.

use fundamental::core::model::typeql::query::{Predicate, Queryable, SortKey};
use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    active: bool,
}

fn filter<M: Queryable>(_condition: impl FnOnce(&M::Fields) -> Predicate) {}

fn sort_by<M: Queryable>(_key: impl FnOnce(&M::Fields) -> SortKey) {}

fn main() {
    filter::<Person>(|p| p.active.gt(false));
    sort_by::<Person>(|p| p.active.asc());
}
