//! An entity plays only a role that a relation declares.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee, Employment::manager))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
}

fn main() {}
