//! A `regex` the literal of a `@regex` cannot hold is refused where it is declared: TypeDB
//! reads `\"` there as the quote alone, and a lone backslash would end nothing.

use fundamental_macros::{Attribute, Entity};
use uuid::Uuid;

#[derive(Attribute)]
#[attribute(regex = r#"^\"\w+\"$"#)]
struct Quoted(String);

#[derive(Entity)]
struct Part {
    #[entity(id)]
    id: Uuid,
    #[entity(regex = r"^\d+\")]
    code: String,
}

fn main() {}
