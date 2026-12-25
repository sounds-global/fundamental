//! What a model declares beside its type is checked where it is written: one connection, an
//! old label only for an attribute type of the model's own, and no retired role of an entity.

use fundamental::core::model::Connection;
use fundamental_macros::{Attribute, Entity};

struct Graph;

impl Connection for Graph {
    const NAME: &'static str = "graph";
}

#[derive(Attribute)]
struct Email(String);

#[derive(Entity)]
#[entity(domain = "graph", connection = Graph)]
struct Node {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    #[entity(was = "mail")]
    email: Email,
}

#[derive(Entity)]
#[entity(retired(roles = ["witness"]))]
struct Company {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(was = "Old Name")]
struct Renamed {
    #[entity(id)]
    id: String,
}

fn main() {}
