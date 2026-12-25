//! A value written into a query is bound as a TypeDB value: a type TypeDB cannot hold does not
//! compile.

use fundamental::typeql::typeql;

fn main() {
    let tags = vec!["engine".to_owned()];
    let _ = typeql! { match $p isa person, has tag $t; $t == {tags}; };
}
