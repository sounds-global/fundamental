//! A field's type is one TypeDB has a value type for: a `u64` would not fit its `integer`.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    visits: u64,
}

fn main() {}
