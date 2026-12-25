//! A `{Type}` and a `{Type::field}` of a hand-written query are Rust paths: a model that does
//! not exist, a field the model does not have and a type that is no model do not compile.

use fundamental::typeql::typeql;
use fundamental_macros::Entity;

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
    name: String,
}

struct Plain;

fn main() {
    let _ = typeql! { match $p isa {Persn}; };
    let _ = typeql! { match $p isa {Person}, has {Person::surname} $n; };
    let _ = typeql! { match $p isa {Plain}; };
}
