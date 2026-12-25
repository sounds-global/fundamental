//! A role that specialises another holds no number of players that role does not, and is
//! played by that role's player or a subtype of it.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Viewing::viewer))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(plays(Listening::listener))]
struct Robot {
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
    #[relation(role(Person), specialises = Interaction::subject)]
    viewer: Option<String>,
}

#[derive(Relation)]
struct Listening {
    #[relation(sub)]
    interaction: Interaction,
    #[relation(role(Robot), specialises = Interaction::subject)]
    listener: String,
}

fn main() {}
