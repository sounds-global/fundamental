//! TypeDB has no lists, so a `Vec` field would lose its order and its duplicates.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    tags: Vec<String>,
}

fn main() {}
