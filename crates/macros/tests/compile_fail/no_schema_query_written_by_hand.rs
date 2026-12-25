//! The schema changes through migrations, never through a query written by hand.

use fundamental::typeql::typeql;

fn main() {
    let _ = typeql! { define entity person; };
}
