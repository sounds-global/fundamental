//! An abstract attribute type has no values of its own, so no model field is of it.

use fundamental_macros::{Attribute, Entity};

#[derive(Attribute)]
#[attribute(abstract)]
struct Id(String);

#[derive(Entity)]
struct Page {
    #[entity(id)]
    id: Id,
}

fn main() {}
