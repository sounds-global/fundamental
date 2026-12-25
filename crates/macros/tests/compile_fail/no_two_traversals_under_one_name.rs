//! Two roles an entity plays are reached under two names.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Friendship::older as friendships, Friendship::younger as friendships))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Friendship {
    #[relation(role(Person))]
    older: String,
    #[relation(role(Person))]
    younger: String,
}

fn main() {}
