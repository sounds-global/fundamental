//! A shared attribute type has one label, its own: an owner cannot rename it.

use fundamental_macros::{Attribute, Entity};

#[derive(Attribute)]
struct Email(String);

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    #[entity(name = "contact")]
    email: Email,
}

fn main() {}
