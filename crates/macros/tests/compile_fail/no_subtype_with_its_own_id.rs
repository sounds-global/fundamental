//! A subtype is identified by its supertype's id, and has none of its own.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Content {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Post {
    #[entity(sub)]
    content: Content,
    #[entity(id)]
    slug: String,
}

fn main() {}
