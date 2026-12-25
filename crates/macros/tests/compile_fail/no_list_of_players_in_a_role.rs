//! A role's players are a set: TypeDB has no lists.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    witnesses: Vec<String>,
}

fn main() {}
