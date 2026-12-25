//! A subtype inherits what its supertype owns, and does not declare it again.

use fundamental_macros::{Attribute, Entity};

#[derive(Attribute)]
struct Email(String);

#[derive(Entity)]
struct Content {
    #[entity(id)]
    id: String,
    contact: Email,
}

#[derive(Entity)]
struct Post {
    #[entity(sub)]
    content: Content,
    author: Email,
}

fn main() {}
