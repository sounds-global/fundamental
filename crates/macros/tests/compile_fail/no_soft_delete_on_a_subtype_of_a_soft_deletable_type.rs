//! A subtype inherits its supertype's soft-delete marker, and does not declare another.

use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(soft_delete, plays(Viewing::viewed))]
struct Content {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(soft_delete)]
struct Post {
    #[entity(sub)]
    content: Content,
    body: String,
}

#[derive(Relation)]
#[relation(soft_delete)]
struct Viewing {
    #[relation(role(Content))]
    viewed: String,
}

#[derive(Relation)]
#[relation(soft_delete)]
struct Rewatching {
    #[relation(sub)]
    viewing: Viewing,
    times: i64,
}

fn main() {}
