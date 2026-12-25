//! A typed query names only the fields its model has.

use fundamental::core::model::typeql::query::{Predicate, Queryable};
use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    name: String,
}

fn filter<M: Queryable>(_condition: impl FnOnce(&M::Fields) -> Predicate) {}

fn main() {
    filter::<Person>(|p| p.surname.eq("Lovelace"));
}
