//! A role specialises one of a supertype, which the relation embeds. The abstract role of the
//! concrete `Interaction` is no error: TypeDB lets a concrete relation relate one.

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
