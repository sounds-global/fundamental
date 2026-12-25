//! Beside its type, a TypeDB model declares how it is addressed (by a key or by its players,
//! and by which roles), the connection it is stored through, what was renamed or retired, and
//! how its attribute newtypes and typed ids behave in a query.

use fundamental_core::model::typeql::query::{Field, FieldHandle, Predicate, Queryable, Var};
use fundamental_core::model::typeql::{
    ByKey, ByPlayers, KeyIdentity, OwnedField, RoleHandle, TypeChanges, Value, ValueType,
};
use fundamental_core::model::{Connection, TypeqlAttribute, TypeqlEntity, TypeqlRelation};
use fundamental_macros::{Attribute, Entity, Identifier, Relation};

/// The typed name of the `graph` connection.
struct Graph;

impl Connection for Graph {
    const NAME: &'static str = "graph";
}

#[derive(Attribute, Debug, Clone, PartialEq)]
#[attribute(abstract)]
struct Contact(String);

#[derive(Attribute, Debug, Clone, PartialEq)]
#[attribute(sub(Contact), was = "mail")]
struct Email(String);

#[derive(Attribute, Debug, Clone, PartialEq)]
struct Age(i64);

#[derive(Attribute, Debug, Clone, PartialEq)]
struct Active(bool);

#[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[identifier(no_sql, no_cql)]
struct PersonId(String);

#[derive(Identifier, Debug, Clone, Copy, PartialEq, Eq)]
#[identifier(no_sql, no_cql)]
struct CompanyId(i64);

#[derive(Entity, Debug, PartialEq)]
#[entity(
    domain = "graph",
    was = "user",
    retired(owns = ["person-fax"]),
    plays(Employment::employee, Marriage::spouse)
)]
struct Person {
    #[entity(id)]
    id: PersonId,
    #[entity(was = "person-fullname")]
    name: String,
    email: Email,
    age: Age,
    active: Active,
}

#[derive(Entity, Debug, PartialEq)]
#[entity(connection = Graph, plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: CompanyId,
}

#[derive(Relation, Debug, PartialEq)]
#[relation(
    connection = Graph,
    was = "job",
    retired(owns = ["employment-grade"], roles = ["witness"])
)]
struct Employment {
    #[relation(role(Person))]
    employee: PersonId,
    #[relation(role(Company), was = "boss")]
    employer: CompanyId,
    #[relation(was = "employment-from")]
    since: i64,
}

#[derive(Relation, Debug, PartialEq)]
struct Marriage {
    #[relation(id)]
    id: i64,
    #[relation(role(Person))]
    spouse: PersonId,
}

/// The id type a keyed relation is addressed by.
fn key_of<R: TypeqlRelation>() -> ValueType
where
    R::Identity: KeyIdentity,
{
    <<R::Identity as KeyIdentity>::Id as OwnedField>::VALUE_TYPE
}

/// The name of the type that says how a relation is identified.
fn identity_of<R: TypeqlRelation>() -> &'static str {
    std::any::type_name::<R::Identity>()
}

/// The attribute and the value a comparison is made with.
fn compared(predicate: Predicate) -> String {
    format!("{predicate:?}")
}

#[test]
fn a_model_is_stored_through_the_connection_it_names() {
    assert_eq!(<Person as TypeqlEntity>::DOMAIN, "graph");
    assert_eq!(<Company as TypeqlEntity>::DOMAIN, "graph");
    assert_eq!(<Employment as TypeqlRelation>::DOMAIN, "graph");
    assert_eq!(<Marriage as TypeqlRelation>::DOMAIN, "default");
}

#[test]
fn an_entity_declares_what_it_and_its_attribute_types_were_called() {
    let changes = <Person as TypeqlEntity>::CHANGES;
    assert_eq!(changes.was, Some("user"));
    assert_eq!(changes.retired_owns, ["person-fax"]);
    assert!(changes.retired_roles.is_empty());
    assert!(changes.roles_were.is_empty());

    let renamed: Vec<_> = <Person as TypeqlEntity>::ATTRIBUTES
        .iter()
        .zip(changes.attributes_were)
        .filter_map(|(attribute, was)| was.map(|was| (was, attribute.label)))
        .collect();
    assert_eq!(
        renamed,
        [("person-fullname", "person-name"), ("mail", "email")]
    );
    assert!(<Company as TypeqlEntity>::CHANGES.is_none());
    assert!(TypeChanges::NONE.is_none());
}

#[test]
fn a_relation_declares_the_roles_that_were_renamed_and_retired() {
    let changes = <Employment as TypeqlRelation>::CHANGES;
    assert_eq!(changes.was, Some("job"));
    assert_eq!(changes.roles_were, [("boss", "employer")]);
    assert_eq!(changes.retired_owns, ["employment-grade"]);
    assert_eq!(changes.retired_roles, ["witness"]);
    assert_eq!(changes.attributes_were, [Some("employment-from")]);
    assert!(<Marriage as TypeqlRelation>::CHANGES.is_none());
}

#[test]
fn an_attribute_type_declares_what_it_was_called_and_a_model_reaches_its_supertypes() {
    assert_eq!(<Email as TypeqlAttribute>::WAS, Some("mail"));
    assert_eq!(<Contact as TypeqlAttribute>::WAS, None);

    let above: Vec<_> = <Person as TypeqlEntity>::ATTRIBUTE_ANCESTORS
        .iter()
        .flat_map(|ancestors| ancestors.iter())
        .map(|attribute| (attribute.label, attribute.is_abstract))
        .collect();
    assert_eq!(above, [("contact", true)]);
}

#[test]
fn a_relation_is_addressed_by_its_key_or_by_its_players() {
    assert_eq!(key_of::<Marriage>(), ValueType::Integer);
    assert_eq!(
        identity_of::<Marriage>(),
        std::any::type_name::<ByKey<i64>>()
    );
    assert_eq!(
        identity_of::<Employment>(),
        std::any::type_name::<ByPlayers>()
    );
}

#[test]
fn each_role_of_a_relation_is_a_handle_typed_by_its_players_id() {
    let roles = <Employment as TypeqlRelation>::Roles::default();
    let employee: RoleHandle<PersonId> = roles.employee;
    let employer: RoleHandle<CompanyId> = roles.employer;

    assert_eq!(employee.player().role, "employee");
    assert_eq!(employee.player().relation, "employment");
    assert_eq!(employee.player().entity, "person");
    assert_eq!(employee.player().key, "person-id");
    assert_eq!(employer.player().role, "employer");
    assert_eq!(employer.player().entity, "company");
}

#[test]
fn a_typed_id_is_a_models_key_and_a_roles_player() {
    assert_eq!(<PersonId as OwnedField>::VALUE_TYPE, ValueType::String);
    assert_eq!(<CompanyId as OwnedField>::VALUE_TYPE, ValueType::Integer);
    assert_eq!(
        PersonId("ada".to_owned()).to_value(),
        Value::String("ada".to_owned())
    );
    assert_eq!(
        <Person as TypeqlEntity>::TYPE.owns[0].attribute,
        "person-id"
    );

    let mut players = Vec::new();
    Employment {
        employee: PersonId("ada".to_owned()),
        employer: CompanyId(7),
        since: 1843,
    }
    .each_player(&mut |role, id| players.push((role.to_owned(), id)));
    assert_eq!(
        players,
        [
            ("employee".to_owned(), Value::String("ada".to_owned())),
            ("employer".to_owned(), Value::Integer(7)),
        ]
    );
}

#[test]
fn a_newtype_is_compared_sorted_and_searched_as_the_value_it_wraps() {
    let person = <Person as Queryable>::Fields::at(Var::slot(0));

    // By the newtype and by the value it wraps.
    assert_eq!(
        compared(person.email.eq(Email("ada@example.com".to_owned()))),
        compared(person.email.eq("ada@example.com"))
    );
    assert_eq!(
        compared(person.age.gte(Age(18))),
        compared(person.age.gte(18))
    );
    assert_eq!(
        compared(person.active.eq(Active(true))),
        compared(person.active.eq(true))
    );

    // Ordered, text and a number exactly when the wrapped value is.
    let _ = person.email.gt("m") & person.email.starts_with("a") & person.email.contains("@");
    let _ = person.email.asc();
    let _ = person.age.sum();
    let _ = person.age.desc();

    // A typed id too.
    let id: &Field<PersonId> = &person.id;
    let _ = id.gt(PersonId("m".to_owned())) & id.starts_with("a");
    let _ = id.asc();
}
