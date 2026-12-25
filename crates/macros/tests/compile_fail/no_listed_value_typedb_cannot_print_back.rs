//! A string a `values` or a `range` names is refused where it is declared when TypeDB would
//! print the schema that holds it as text it cannot read back: one backslash right before a
//! double quote, or at the end.

use fundamental_macros::{Attribute, Entity};
use uuid::Uuid;

#[derive(Attribute)]
#[attribute(values(r"C:\temp", r#"say \"hi\""#))]
struct Quoted(String);

#[derive(Entity)]
struct Folder {
    #[entity(id)]
    id: Uuid,
    #[entity(range(max = r"C:\"))]
    path: String,
}

fn main() {}
