//! `{Type::alive($v)}` names a deleted player `$d_v` inside its `not`: a query that names that
//! variable itself, a function that takes it as an argument, and a form that is not a model
//! and one variable, do not compile.

use fundamental::typeql;
use fundamental::typeql::Stream;
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(soft_delete, plays(Authorship::author))]
struct Author {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
#[relation(soft_delete)]
struct Authorship {
    #[relation(role(Author))]
    author: String,
}

#[typeql::function]
fn kept(d_w: &Author) -> Stream<Authorship> {
    typeql! {
        match $w isa {Authorship}; {Authorship::alive($w)};
        return { $w };
    }
}

fn main() {
    let _ = typeql! { match $w isa {Authorship}, links ($d_w); {Authorship::alive($w)}; };
    let _ = typeql! { match $a isa {Author}; {Author::living($a)}; };
    let _ = typeql! { match $a isa {Author}; {Author::alive($a, $b)}; };
    let _ = typeql! { match $a isa {Author::alive($a)}; };
}
