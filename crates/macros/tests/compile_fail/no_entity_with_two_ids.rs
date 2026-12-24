//! An entity is keyed by one attribute.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    #[entity(id)]
    passport: String,
}

fn main() {}
