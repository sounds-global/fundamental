//! An id is exactly one value.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: Option<String>,
}

fn main() {}
