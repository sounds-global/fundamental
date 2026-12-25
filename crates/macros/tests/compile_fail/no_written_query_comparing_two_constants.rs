//! A comparison of two literals crashes TypeDB 3.15.0, so a hand-written query that holds one
//! is refused where it is written, in tokens and as a string, at any depth.

use fundamental::typeql::typeql;

fn main() {
    let _ = typeql! {
        match $p isa person; 1 == 0;
        select $p;
    };
    let _ = typeql!("match $p isa person; not { 'a' like 'a'; }; select $p;");
}
