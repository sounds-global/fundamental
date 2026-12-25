//! TypeDB refuses a relation type that relates no role.

use fundamental_macros::Relation;

#[derive(Relation)]
struct Employment {
    since: i64,
}

fn main() {}
