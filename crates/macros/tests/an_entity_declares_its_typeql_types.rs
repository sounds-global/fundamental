//! `#[derive(Entity)]` and `#[derive(Attribute)]` declare the TypeQL types a model is stored as.

use std::collections::BTreeSet;

use fundamental_core::Model;
use fundamental_core::model::typeql::{
    Cardinality, DecodeRefusal, OwnedField, OwnedValues, Value, ValueConstraint, ValueType,
};
use fundamental_core::model::{TypeqlAttribute, TypeqlEntity};
use fundamental_macros::{Attribute, Entity};
use uuid::Uuid;

#[derive(Attribute)]
#[attribute(regex = "^.+@.+$")]
struct Email(String);

#[derive(Attribute)]
#[attribute(name = "ranking", independent, range(min = 0, max = 100))]
struct Score(i64);

#[derive(Attribute)]
#[attribute(values("draft", "live"))]
struct PublicationState(String);

#[derive(Entity)]
struct Person {
    #[entity(id)]
    id: Uuid,
    name: String,
    nickname: Option<String>,
    tags: BTreeSet<String>,
    #[entity(unique)]
    email: Email,
    #[entity(range(min = 0, max = 150))]
    age: Option<u8>,
    score: Score,
}

#[derive(Entity)]
#[entity(name = "article")]
struct BlogPost {
    #[entity(id)]
    id: Uuid,
    #[entity(name = "headline", regex = "^\\S")]
    title: String,
    state: PublicationState,
    created_at: i64,
    // A reader may write to the same address as a person: one attribute type, two owners.
    contact: Option<Email>,
}

/// Every statement `types` and `attributes` write, as the body of one `define` the pinned
/// grammar parses.
fn defined(types: &[String], attributes: &[String]) {
    let query = format!("define\n{}\n{}", attributes.join("\n"), types.join("\n"));
    if let Err(refusal) = typeql::parse_query(&query) {
        panic!("TypeQL refused:\n{query}\n{refusal}");
    }
}

#[test]
fn an_entity_is_labelled_by_its_name_in_kebab_case() {
    assert_eq!(Person::TYPE.label, "person");
    assert_eq!(Person::TYPE_NAME, "Person");
}

#[test]
fn a_given_name_is_the_entitys_label_and_its_fields_prefix() {
    assert_eq!(BlogPost::TYPE.label, "article");
    assert_eq!(BlogPost::TYPE.owns[0].attribute, "article-id");
    assert_eq!(BlogPost::TYPE.owns[3].attribute, "article-created-at");
}

#[test]
fn a_plain_field_gets_an_attribute_type_of_the_entitys_own() {
    let name = Person::ATTRIBUTES[1];
    assert_eq!(name.label, "person-name");
    assert_eq!(name.value, ValueType::String);
    assert!(name.constraints.is_empty());
    assert!(!name.independent);
}

#[test]
fn a_given_field_name_is_the_whole_label() {
    assert_eq!(BlogPost::ATTRIBUTES[1].label, "headline");
    assert_eq!(BlogPost::TYPE.owns[1].attribute, "headline");
}

#[test]
fn the_id_is_the_key() {
    let id = Person::TYPE.owns[0];
    assert_eq!(id.attribute, "person-id");
    assert!(id.key);
    assert!(id.unique);
    assert_eq!(id.cardinality, Cardinality::ONE);
}

#[test]
fn the_id_is_read_back_from_the_model() {
    let id = Uuid::from_u128(7);
    let person = Person {
        id,
        name: "Ada".to_owned(),
        nickname: None,
        tags: BTreeSet::new(),
        email: Email("ada@example.com".to_owned()),
        age: Some(36),
        score: Score(99),
    };
    assert_eq!(person.id(), &id);
    // Every field is read, so none is dead code.
    let Person {
        name,
        nickname,
        tags,
        email,
        age,
        score,
        ..
    } = person;
    assert_eq!((name.as_str(), nickname, tags.len()), ("Ada", None, 0));
    assert_eq!(
        (email.0.as_str(), age, score.0),
        ("ada@example.com", Some(36), 99)
    );
}

#[test]
fn an_entity_under_a_given_name_is_a_model_like_any_other() {
    let id = Uuid::from_u128(9);
    let post = BlogPost {
        id,
        title: "Notes".to_owned(),
        state: PublicationState("draft".to_owned()),
        created_at: 1,
        contact: None,
    };
    assert_eq!(post.id(), &id);
    // Every field is read, so none is dead code.
    let BlogPost {
        title,
        state,
        created_at,
        contact,
        ..
    } = post;
    assert_eq!((title.as_str(), state.0.as_str()), ("Notes", "draft"));
    assert_eq!((created_at, contact.map(|email| email.0)), (1, None));
}

#[test]
fn a_fields_type_says_how_many_values_it_holds() {
    let owns = Person::TYPE.owns;
    assert_eq!(owns[1].cardinality, Cardinality::ONE, "name: String");
    assert_eq!(
        owns[2].cardinality,
        Cardinality::OPTIONAL,
        "nickname: Option<String>"
    );
    assert_eq!(
        owns[3].cardinality,
        Cardinality::MANY,
        "tags: BTreeSet<String>"
    );
}

#[test]
fn a_derived_attribute_is_one_type_under_its_own_label() {
    assert_eq!(Email::TYPE.label, "email");
    assert_eq!(
        Email::TYPE.constraints,
        &[ValueConstraint::Regex("^.+@.+$")]
    );
    assert_eq!(<Email as OwnedField>::SHARED, Some(Email::TYPE));
    let score = Score::TYPE;
    assert_eq!(score.label, "ranking");
    assert!(score.independent);
    assert_eq!(score.value, ValueType::Integer);
}

#[test]
fn two_entities_share_a_derived_attribute_type() {
    assert_eq!(Person::TYPE.owns[4].attribute, "email");
    assert_eq!(BlogPost::TYPE.owns[4].attribute, "email");
    assert_eq!(Person::ATTRIBUTES[4], Email::TYPE);
    assert_eq!(BlogPost::ATTRIBUTES[4], Email::TYPE);
}

#[test]
fn a_unique_field_is_unique_and_no_key() {
    let email = Person::TYPE.owns[4];
    assert!(email.unique);
    assert!(!email.key);
}

#[test]
fn a_fields_constraints_are_on_its_ownership() {
    let age = Person::TYPE.owns[5];
    assert_eq!(
        age.constraints,
        &[ValueConstraint::Range {
            from: Some("0"),
            to: Some("150"),
        }]
    );
    assert!(Person::ATTRIBUTES[5].constraints.is_empty());
}

#[test]
fn an_entity_is_written_as_its_define_statement() {
    assert_eq!(
        Person::TYPE.to_string(),
        "entity person, owns person-id @key, owns person-name @card(1..1), \
         owns person-nickname @card(0..1), owns person-tags @card(0..), \
         owns email @unique @card(1..1), owns person-age @card(0..1) @range(0..150), \
         owns ranking @card(1..1);"
    );
}

#[test]
fn what_the_derives_declare_is_valid_typeql() {
    let attributes: Vec<String> = Person::ATTRIBUTES
        .iter()
        .chain(BlogPost::ATTRIBUTES)
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    defined(
        &[Person::TYPE.to_string(), BlogPost::TYPE.to_string()],
        &attributes,
    );
}

/// Ada, with every kind of field filled in.
fn ada() -> Person {
    Person {
        id: Uuid::from_u128(7),
        name: "Ada".to_owned(),
        nickname: Some("Countess".to_owned()),
        tags: BTreeSet::from(["maths".to_owned(), "engines".to_owned()]),
        email: Email("ada@example.com".to_owned()),
        age: None,
        score: Score(99),
    }
}

/// What `person` owns, as TypeDB would return it.
fn owned_by(person: &Person) -> Vec<(String, Value)> {
    let mut owned = Vec::new();
    person.each_owned(&mut |label, value| owned.push((label.to_owned(), value)));
    owned
}

#[test]
fn an_entity_hands_out_every_value_it_owns_under_its_label() {
    let owned = owned_by(&ada());
    let labels: Vec<&str> = owned.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "person-id",
            "person-name",
            "person-nickname",
            "person-tags",
            "person-tags",
            "email",
            "ranking"
        ],
        "an absent `age` owns nothing, and each tag is one value"
    );
    assert_eq!(owned[5].1, Value::String("ada@example.com".to_owned()));
    assert_eq!(owned[6].1, Value::Integer(99));
}

#[test]
fn an_entity_is_read_back_from_what_it_owns() {
    let mut owned = owned_by(&ada());
    owned.reverse();
    let read = Person::from_owned(&mut OwnedValues::new(owned)).expect("decoded");
    assert_eq!(owned_by(&read), owned_by(&ada()));
}

#[test]
fn an_entity_missing_a_required_value_is_refused() {
    let mut owned = owned_by(&ada());
    owned.retain(|(label, _)| label != "email");
    assert_eq!(
        Person::from_owned(&mut OwnedValues::new(owned)).err(),
        Some(DecodeRefusal::Missing { attribute: "email" })
    );
}

#[test]
fn a_values_constraint_is_written_as_typeql_literals() {
    assert_eq!(
        PublicationState::TYPE.to_string(),
        r#"attribute publication-state, value string @values("draft", "live");"#
    );
}
