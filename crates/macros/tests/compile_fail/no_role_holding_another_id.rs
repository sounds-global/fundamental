//! A role field holds the id of the entity that plays it, and no other type.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: i64,
}

fn main() {}
