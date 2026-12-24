//! A label is not a word TypeQL reserves, whether it comes from the type's name or is given.

use fundamental_macros::{Attribute, Entity};

#[derive(Entity)]
struct Match {
    #[entity(id)]
    id: String,
}

#[derive(Attribute)]
#[attribute(name = "has.dots")]
struct Dotted(String);

fn main() {}
