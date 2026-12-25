//! A row is read from the variables its query selects: a field named after another does not
//! compile.

use fundamental::typeql::{TypeqlPool, TypeqlRow, typeql};

#[derive(TypeqlRow)]
struct Named {
    n: String,
    age: i64,
}

fn read(pool: &TypeqlPool) {
    let query = typeql! { match $p isa person, has name $n, has age $a; select $n, $a; };
    let _ = pool.query(&query).rows::<Named>();
}

fn main() {}
