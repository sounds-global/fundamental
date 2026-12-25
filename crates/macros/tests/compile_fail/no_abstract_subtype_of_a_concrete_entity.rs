//! TypeDB has no abstract subtype of a concrete type.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Content {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(abstract)]
struct Draft {
    #[entity(sub)]
    content: Content,
}

fn main() {}
