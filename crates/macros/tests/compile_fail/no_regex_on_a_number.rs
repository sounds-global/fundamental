//! `@regex` constrains a string.

use fundamental_macros::{Attribute, Entity};

#[derive(Attribute)]
#[attribute(regex = "^[0-9]+$")]
struct Score(i64);

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    #[entity(regex = "^[0-9]+$")]
    age: i64,
}

fn main() {}
