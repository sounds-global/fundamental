//! `#[derive(Entity)]` and `#[derive(Relation)]` generate the typed handle a query's closures
//! are handed: a field for each attribute, a method for each role that leads on.

use std::collections::BTreeSet;

use fundamental_core::model::typeql::query::{
    Comparator, FieldHandle, Hop, Predicate, Queryable, Subject, Var,
};
use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers, Value};
use fundamental_macros::{Entity, Relation};

#[derive(Entity, Debug, PartialEq)]
#[entity(plays(Employment::employee as employments, Mentorship::mentor, Mentorship::mentee))]
struct Person {
    #[entity(id)]
    id: String,
    #[entity(name = "full-name")]
    name: String,
    nickname: Option<String>,
    tags: BTreeSet<String>,
}

#[derive(Entity, Debug, PartialEq)]
#[entity(name = "firm", plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: String,
}

#[derive(Relation, Debug, PartialEq)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
    #[relation(role(Company))]
    employer: String,
    since: i64,
}

#[derive(Relation, Debug, PartialEq)]
struct Mentorship {
    #[relation(role(Person))]
    mentor: String,
    #[relation(role(Person))]
    mentee: String,
}

fn fields<M: Queryable>() -> M::Fields {
    M::Fields::at(Var::slot(0))
}

fn compared(predicate: Predicate) -> (Var, &'static str, Comparator, Value) {
    match predicate {
        Predicate::Compare {
            subject: Subject::Attribute { owner, attribute },
            comparator,
            value,
        } => (owner, attribute, comparator, value),
        other => panic!("not a comparison of an attribute: {other:?}"),
    }
}

#[test]
fn each_field_of_the_model_is_a_field_of_the_handle_under_its_attributes_label() {
    let person = fields::<Person>();

    let (owner, attribute, comparator, value) = compared(person.name.eq("Ada"));
    assert_eq!(owner, Var::slot(0));
    assert_eq!(attribute, "full-name");
    assert_eq!(comparator, Comparator::Eq);
    assert_eq!(value, Value::String("Ada".to_owned()));
    let (_, attribute, ..) = compared(person.id.eq("ada"));
    assert_eq!(attribute, "person-id");
    let (_, attribute, ..) = compared(fields::<Employment>().since.gt(2020));
    assert_eq!(attribute, "employment-since");
}

#[test]
fn an_optional_and_a_set_field_are_handles_of_their_own_shape() {
    let person = fields::<Person>();

    assert!(matches!(person.nickname.is_none(), Predicate::Not(_)));
    assert!(matches!(person.tags.is_empty(), Predicate::Not(_)));
    let (_, attribute, ..) = compared(person.tags.contains("x"));
    assert_eq!(attribute, "person-tags");
}

#[test]
fn a_played_role_is_traversed_under_its_given_name_or_its_relations_and_its_own() {
    let person = fields::<Person>();
    let relation = |relation, role| Var::slot(0).hop(Hop::Relation { relation, role });

    assert_eq!(
        person.employments().into_var(),
        relation("employment", "employee")
    );
    assert_eq!(
        person.mentorship_mentor().into_var(),
        relation("mentorship", "mentor")
    );
    assert_eq!(
        person.mentorship_mentee().into_var(),
        relation("mentorship", "mentee")
    );
    assert_eq!(
        fields::<Company>().employment_employer().into_var(),
        relation("employment", "employer")
    );
}

#[test]
fn a_relations_role_is_traversed_to_its_player_under_the_fields_name() {
    let employment = fields::<Employment>();

    let employer = employment.employer().into_var();
    assert_eq!(employer, Var::slot(0).hop(Hop::Player { role: "employer" }));
    let (owner, attribute, ..) =
        compared(employment.employee().any(|p| p.name.eq("Ada")).into_body());
    assert_eq!(owner, Var::slot(0).hop(Hop::Player { role: "employee" }));
    assert_eq!(attribute, "full-name");
}

/// The condition inside a traversal's `any`.
trait IntoBody {
    fn into_body(self) -> Predicate;
}

impl IntoBody for Predicate {
    fn into_body(self) -> Predicate {
        match self {
            Self::Exists {
                body: Some(body), ..
            } => *body,
            other => panic!("not a traversal with a condition: {other:?}"),
        }
    }
}

#[test]
fn a_model_is_queried_under_its_label_and_names_who_plays_its_roles() {
    assert_eq!(<Person as Queryable>::LABEL, "person");
    assert_eq!(<Company as Queryable>::LABEL, "firm");
    assert_eq!(<Employment as Queryable>::LABEL, "employment");
    assert!(<Person as Queryable>::PLAYERS.is_empty());
    assert_eq!(
        <Employment as Queryable>::PLAYERS,
        [
            RolePlayer {
                role: "employee",
                relation: "employment",
                is_abstract: false,
                entity: "person",
                key: "person-id"
            },
            RolePlayer {
                role: "employer",
                relation: "employment",
                is_abstract: false,
                entity: "firm",
                key: "firm-id"
            },
        ]
    );
}

#[test]
fn a_model_is_read_back_from_what_a_query_answers_for_it() {
    let text = |text: &str| Value::String(text.to_owned());
    let owned = OwnedValues::new(vec![
        ("person-id".to_owned(), text("ada")),
        ("full-name".to_owned(), text("Ada")),
        ("person-tags".to_owned(), text("x")),
    ]);
    let person = <Person as Queryable>::from_parts(RolePlayers::new(Vec::new()), owned);
    assert_eq!(
        person.expect("read"),
        Person {
            id: "ada".to_owned(),
            name: "Ada".to_owned(),
            nickname: None,
            tags: BTreeSet::from(["x".to_owned()]),
        }
    );

    let players = RolePlayers::new(vec![
        ("employee".to_owned(), text("ada")),
        ("employer".to_owned(), text("acme")),
    ]);
    let owned = OwnedValues::new(vec![("employment-since".to_owned(), Value::Integer(1843))]);
    let employment = <Employment as Queryable>::from_parts(players, owned);
    assert_eq!(
        employment.expect("read"),
        Employment {
            employee: "ada".to_owned(),
            employer: "acme".to_owned(),
            since: 1843,
        }
    );
}
