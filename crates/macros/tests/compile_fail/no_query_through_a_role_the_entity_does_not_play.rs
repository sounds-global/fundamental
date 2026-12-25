//! A typed query traverses only the relations its entity declares it plays a role in.

use fundamental::core::model::typeql::query::{Predicate, Queryable};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee as employments))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
    #[relation(role(Company))]
    employer: String,
}

fn filter<M: Queryable>(_condition: impl FnOnce(&M::Fields) -> Predicate) {}

fn main() {
    filter::<Company>(|c| c.employments().exists());
}
