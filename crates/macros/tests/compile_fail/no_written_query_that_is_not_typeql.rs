//! A hand-written query is held to TypeDB's grammar where it is written.

use fundamental::typeql::typeql;

fn main() {
    let _ = typeql! {
        match $p isa person, has name $n
        select $p;
    };
}
