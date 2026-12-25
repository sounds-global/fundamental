//! A typed query compares a field only with a value of the field's own type.

use fundamental::core::model::typeql::query::{Predicate, Queryable};
use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    age: Option<u8>,
}

fn filter<M: Queryable>(_condition: impl FnOnce(&M::Fields) -> Predicate) {}

fn main() {
    filter::<Person>(|p| p.age.gte("eighteen"));
}
