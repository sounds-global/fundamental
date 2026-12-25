//! A role names the entity that plays it: the relation is written by matching that entity.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role)]
    employee: String,
}

fn main() {}
