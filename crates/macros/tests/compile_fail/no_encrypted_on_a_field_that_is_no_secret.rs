//! `encrypted` says which key a secret is sealed under: it does not make a plain field one.

use fundamental_macros::Entity;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii")]
    diagnosis: String,
}

fn main() {}
