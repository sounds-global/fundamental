//! A role is named as a field of the relation's roles, with the id type that field holds: a
//! role the relation does not relate, and an id of another type, do not compile.

use fundamental::core::model::TypeqlRelation;
use fundamental::core::model::typeql::{OwnedField, RoleHandle};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Entity)]
#[entity(plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: i64,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
    #[relation(role(Company))]
    employer: i64,
}

/// What a repository's `of_player` asks for.
fn of_player<R: TypeqlRelation, Id: OwnedField>(
    _role: impl FnOnce(&R::Roles) -> RoleHandle<Id>,
    _id: &Id,
) {
}

fn main() {
    of_player::<Employment, _>(|roles| roles.employee, &"ada".to_owned());
    of_player::<Employment, _>(|roles| roles.employer, &7);

    of_player::<Employment, _>(|roles| roles.boss, &"ada".to_owned());
    of_player::<Employment, _>(|roles| roles.employer, &"acme".to_owned());
}
