//! `{Type::alive($v)}` and `{Type::deleted($v)}` ask what the model's soft delete holds: a
//! model with nothing that hides an instance, and one with no marker of its own, do not compile.

use fundamental::typeql::typeql;
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(soft_delete, plays(Review::reviewer))]
struct Author {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(plays(Review::book))]
struct Book {
    #[entity(id)]
    id: String,
}

/// Hidden with its reviewer, and never deleted itself.
#[derive(Relation)]
struct Review {
    #[relation(role(Author))]
    reviewer: String,
    #[relation(role(Book))]
    book: String,
}

fn main() {
    let _ = typeql! { match $a isa {Author}; {Author::alive($a)}; {Author::deleted($a)}; };
    let _ = typeql! { match $r isa {Review}; {Review::alive($r)}; };
    let _ = typeql! { match $b isa {Book}; {Book::alive($b)}; };
    let _ = typeql! { match $r isa {Review}; {Review::deleted($r)}; };
}
