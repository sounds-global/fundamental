//! An entity plays only a role that names it as its player.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee, Employment::employer))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
    #[relation(role(Company))]
    employer: String,
}

fn main() {}
