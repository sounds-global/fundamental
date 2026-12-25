//! `specialises` names a role field of the supertype the relation embeds.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Viewing::viewer))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
#[relation(abstract)]
struct Interaction {
    #[relation(role(Person), abstract)]
    subject: String,
}

#[derive(Relation)]
struct Viewing {
    #[relation(sub)]
    interaction: Interaction,
    #[relation(role(Person), specialises = Interaction::object)]
    viewer: String,
}

fn main() {}
