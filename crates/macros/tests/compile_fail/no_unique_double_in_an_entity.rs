//! TypeDB refuses `@unique` and `@key` on a `double`.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Reading {
    #[entity(id)]
    id: String,
    #[entity(unique)]
    value: f64,
}

fn main() {}
