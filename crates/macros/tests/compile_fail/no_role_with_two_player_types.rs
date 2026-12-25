//! One entity type plays a role: a role of several player types is not supported.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Company {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person, Company))]
    employer: String,
}

fn main() {}
