//! An abstract role is one of an abstract relation, and a role specialises one of a supertype.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Interaction {
    #[relation(role(Person), abstract)]
    subject: String,
}

#[derive(Relation)]
struct Viewing {
    #[relation(role(Person), specialises = Interaction::subject)]
    viewer: String,
}

fn main() {}
