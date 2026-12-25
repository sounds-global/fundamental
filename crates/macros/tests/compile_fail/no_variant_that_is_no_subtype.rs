//! Every variant of a choice of subtypes holds the supertype or an entity below it, and none
//! holds an abstract type.

use fundamental_macros::{Entity, Subtypes};

#[derive(Entity)]
#[entity(abstract)]
struct Content {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
struct Post {
    #[entity(sub)]
    content: Content,
}

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Subtypes)]
#[subtypes(of = Content)]
enum AnyContent {
    Post(Post),
    Person(Person),
}

#[derive(Subtypes)]
#[subtypes(of = Content)]
enum ContentOrPost {
    Content(Content),
    Post(Post),
}

fn main() {}
