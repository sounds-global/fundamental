//! A function's arguments and what it returns are TypeQL types: a Rust type with none does not
//! compile.

use fundamental::typeql;
use fundamental::typeql::Stream;
use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[typeql::function]
fn tagged(tags: Vec<String>) -> Stream<Person> {
    typeql! { match $p isa {Person}; return { $p }; }
}

#[typeql::function]
fn tags() -> Stream<Vec<String>> {
    typeql! { match $p isa {Person}, has tag $t; return { $t }; }
}

fn main() {}
