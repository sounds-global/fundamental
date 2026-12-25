//! An attribute newtype is ordered, searched and summed in a typed query exactly when the value
//! it wraps is.

use fundamental::core::model::typeql::query::{Predicate, Queryable, Reducer, SortKey};
use fundamental_macros::{Attribute, Entity};

#[derive(Attribute)]
struct Active(bool);

#[derive(Attribute)]
struct Email(String);

#[derive(Attribute)]
struct Age(i64);

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    active: Active,
    email: Email,
    age: Age,
}

fn filter<M: Queryable>(_condition: impl FnOnce(&M::Fields) -> Predicate) {}

fn sort_by<M: Queryable>(_key: impl FnOnce(&M::Fields) -> SortKey) {}

fn aggregate<M: Queryable, V>(_reducer: impl FnOnce(&M::Fields) -> Reducer<V>) {}

fn main() {
    filter::<Person>(|p| p.email.gt("m") & p.email.starts_with("a") & p.age.gte(18));
    filter::<Person>(|p| p.active.eq(true) & p.age.lt(Age(65)));
    sort_by::<Person>(|p| p.email.asc());
    aggregate::<Person, _>(|p| p.age.sum());

    filter::<Person>(|p| p.active.gt(false));
    sort_by::<Person>(|p| p.active.asc());
    filter::<Person>(|p| p.age.starts_with("1"));
    aggregate::<Person, _>(|p| p.email.sum());
    filter::<Person>(|p| p.age.eq("eighteen"));
}
