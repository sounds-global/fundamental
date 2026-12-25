// The domain of the guide (`fundamental_typeql::guide`): people, the companies that employ
// them, and the contracts they sign. Every sample of the guide is written against these
// models, and `tour.rs` runs them against a database.

use std::collections::BTreeSet;

use fundamental_macros::{Attribute, Entity, Identifier, Relation, Subtypes};
use fundamental_typeql::migration::{TypeqlMigrations, TypeqlSchema};
use fundamental_typeql::{Stream, function, typeql};

/// An address: one attribute type, shared by every model with a field of it.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
#[attribute(regex = "^.+@.+$")]
pub struct Email(pub String);

/// The id of a person. A `PersonId` is not a `CompanyId`.
#[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[identifier(no_sql, no_cql)]
pub struct PersonId(pub String);

/// The id of a company.
#[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[identifier(no_sql, no_cql)]
pub struct CompanyId(pub String);

/// Someone who may be employed, sign a contract and witness one.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(
    Employment::employee as employments,
    Contract::employee,
    Contract::witnesses
))]
pub struct Person {
    #[entity(id)]
    pub id: PersonId,
    pub name: String,
    #[entity(unique)]
    pub email: Email,
    pub nickname: Option<String>,
    pub skills: BTreeSet<String>,
    #[entity(range(min = 0, max = 150))]
    pub age: Option<i64>,
}

/// Who employs. A start-up is a company too.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Employment::employer, Contract::employer))]
pub struct Company {
    #[entity(id)]
    pub id: CompanyId,
    pub name: String,
    pub email: Option<Email>,
}

/// A company that is still young: everything a company is, and the year it was founded.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Startup {
    #[entity(sub)]
    pub company: Company,
    pub founded: i64,
}

/// A company, read as the exact type it is stored as.
#[derive(Subtypes, Debug, Clone, PartialEq)]
#[subtypes(of = Company)]
pub enum AnyCompany {
    Company(Company),
    Startup(Startup),
}

/// One person's time at one company. It has no key: its players are its identity.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Employment {
    #[relation(role(Person))]
    pub employee: PersonId,
    #[relation(role(Company))]
    pub employer: CompanyId,
    pub since: i64,
    pub title: Option<String>,
}

/// A signed contract. It has a key of its own, so two may have the same players.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Contract {
    #[relation(id)]
    pub number: String,
    #[relation(role(Person))]
    pub employee: PersonId,
    #[relation(role(Company))]
    pub employer: CompanyId,
    #[relation(role(Person))]
    pub witnesses: BTreeSet<PersonId>,
    pub salary: i64,
}

/// Everyone employed by a company that employs `person`, and not `person`.
#[function]
pub fn colleagues(person: &Person) -> Stream<Person> {
    typeql! {
        match
            $mine isa {Employment}, links ({Employment::employee}: $person, {Employment::employer}: $c);
            $theirs isa {Employment}, links ({Employment::employee}: $other, {Employment::employer}: $c);
            not { $other is $person; };
        return { $other };
    }
}

/// How many people `company` employs.
#[function]
pub fn head_count(company: &Company) -> i64 {
    typeql! {
        match $e isa {Employment}, links ({Employment::employer}: $company);
        return count;
    }
}

/// Every model and function of the domain: what its migrations are generated from.
pub fn schema() -> TypeqlSchema {
    TypeqlSchema::new()
        .entity::<Person>()
        .entity::<Company>()
        .entity::<Startup>()
        .relation::<Employment>()
        .relation::<Contract>()
        .function::<colleagues>()
        .function::<head_count>()
}

/// The domain's schema with the migration files generated from it, beside this file.
pub fn migrations() -> TypeqlMigrations {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/people_and_companies/migrations"
    );
    TypeqlMigrations::new(schema(), dir)
}
