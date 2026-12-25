//! A number a `values` or a `range` names is refused where it is declared when TypeDB cannot
//! hold it, and a list that names one value in two spellings is refused too.

use fundamental_macros::{Attribute, Entity};
use uuid::Uuid;

#[derive(Attribute)]
#[attribute(values(0.1, 2.0, 0.10))]
struct Ratio(f64);

#[derive(Entity)]
struct Counter {
    #[entity(id)]
    id: Uuid,
    #[entity(range(max = 9223372036854775808))]
    count: i64,
}

fn main() {}
