//! A TypeDB type is a subtype of one type: a second `#[entity(sub)]` field is refused.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Content {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Asset {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Post {
    #[entity(sub)]
    content: Content,
    #[entity(sub)]
    asset: Asset,
}

fn main() {}
