//! `#[derive(Relation)]` declares a TypeQL relation type, and `#[entity(plays(...))]` the roles
//! an entity plays in it.

use std::collections::BTreeSet;

use fundamental_core::Model;
use fundamental_core::model::typeql::{
    Cardinality, DecodeRefusal, OwnedValues, Plays, RolePlayer, RolePlayers, Value,
    ValueConstraint, ValueRefusal, ValueType,
};
use fundamental_core::model::{TypeqlAttribute, TypeqlEntity, TypeqlRelation};
use fundamental_macros::{Attribute, Entity, Relation};
use uuid::Uuid;

#[derive(Attribute, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CompanyId(String);

#[derive(Attribute, Debug, Clone, PartialEq)]
#[attribute(values("full-time", "part-time"))]
struct Contract(String);

#[derive(Entity)]
#[entity(plays(Employment::employee))]
#[entity(plays(Employment::witnesses, Marriage::spouses, Employment::referee))]
struct Person {
    #[entity(id)]
    id: Uuid,
    name: String,
}

#[derive(Entity)]
#[entity(name = "organisation", plays(Employment::employer))]
struct Company {
    #[entity(id)]
    id: CompanyId,
}

#[derive(Relation, Debug, PartialEq)]
struct Employment {
    #[relation(role(Person))]
    employee: Uuid,
    #[relation(role(Company), name = "hirer")]
    employer: CompanyId,
    since: i64,
    #[relation(role(Person))]
    witnesses: BTreeSet<Uuid>,
    #[relation(role(Person))]
    referee: Option<Uuid>,
    contract: Contract,
    #[relation(name = "wage", range(min = 0))]
    salary: Option<i64>,
    notes: BTreeSet<String>,
}

#[derive(Relation, Debug, PartialEq)]
#[relation(name = "wedlock")]
struct Marriage {
    #[relation(id)]
    id: Uuid,
    #[relation(role(Person))]
    spouses: BTreeSet<Uuid>,
    #[relation(unique)]
    licence: String,
}

/// An employment with every kind of role and field filled in.
fn employment() -> Employment {
    Employment {
        employee: Uuid::from_u128(1),
        employer: CompanyId("acme".to_owned()),
        since: 1843,
        witnesses: BTreeSet::from([Uuid::from_u128(3), Uuid::from_u128(2)]),
        referee: None,
        contract: Contract("full-time".to_owned()),
        salary: Some(100),
        notes: BTreeSet::from(["engines".to_owned()]),
    }
}

/// The players of `relation`, as TypeDB would return them: each role's name and a player's id.
fn players_of<R: TypeqlRelation>(relation: &R) -> Vec<(String, Value)> {
    let mut players = Vec::new();
    relation.each_player(&mut |role, id| players.push((role.to_owned(), id)));
    players
}

/// What `relation` owns, as TypeDB would return it.
fn owned_by<R: TypeqlRelation>(relation: &R) -> Vec<(String, Value)> {
    let mut owned = Vec::new();
    relation.each_owned(&mut |label, value| owned.push((label.to_owned(), value)));
    owned
}

fn id(number: u128) -> Value {
    Value::String(Uuid::from_u128(number).to_string())
}

#[test]
fn a_relation_is_labelled_by_its_name_in_kebab_case() {
    assert_eq!(Employment::TYPE.label, "employment");
    assert_eq!(Employment::TYPE_NAME, "Employment");
    assert_eq!(Employment::DOMAIN, "default");
}

#[test]
fn a_given_name_is_the_relations_label_and_its_fields_prefix() {
    assert_eq!(Marriage::TYPE.label, "wedlock");
    assert_eq!(Marriage::TYPE.owns[0].attribute, "wedlock-id");
    assert_eq!(Marriage::TYPE.owns[1].attribute, "wedlock-licence");
}

#[test]
fn a_role_is_named_by_its_field_unless_a_name_is_given() {
    let names: Vec<&str> = Employment::TYPE
        .relates
        .iter()
        .map(|role| role.name)
        .collect();
    assert_eq!(names, ["employee", "hirer", "witnesses", "referee"]);
    assert_eq!(
        Employment::ROLE_FIELDS,
        ["employee", "employer", "witnesses", "referee"]
    );
}

#[test]
fn a_role_fields_type_says_how_many_may_play_it() {
    let relates = Employment::TYPE.relates;
    assert_eq!(relates[0].cardinality, Cardinality::ONE, "employee: Uuid");
    assert_eq!(
        relates[2].cardinality,
        Cardinality::MANY,
        "witnesses: BTreeSet<Uuid>"
    );
    assert_eq!(
        relates[3].cardinality,
        Cardinality::OPTIONAL,
        "referee: Option<Uuid>"
    );
}

#[test]
fn a_role_knows_the_entity_that_plays_it_and_the_key_it_is_found_by() {
    assert_eq!(
        Employment::PLAYERS,
        [
            RolePlayer {
                role: "employee",
                relation: "employment",
                is_abstract: false,
                entity: "person",
                key: "person-id",
            },
            RolePlayer {
                role: "hirer",
                relation: "employment",
                is_abstract: false,
                entity: "organisation",
                key: "company-id",
            },
            RolePlayer {
                role: "witnesses",
                relation: "employment",
                is_abstract: false,
                entity: "person",
                key: "person-id",
            },
            RolePlayer {
                role: "referee",
                relation: "employment",
                is_abstract: false,
                entity: "person",
                key: "person-id",
            },
        ]
    );
}

#[test]
fn every_field_that_is_no_role_is_an_owned_attribute() {
    let labels: Vec<&str> = Employment::TYPE
        .owns
        .iter()
        .map(|owns| owns.attribute)
        .collect();
    assert_eq!(
        labels,
        ["employment-since", "contract", "wage", "employment-notes"]
    );
    let owns = Employment::TYPE.owns;
    assert_eq!(owns[0].cardinality, Cardinality::ONE);
    assert_eq!(owns[2].cardinality, Cardinality::OPTIONAL);
    assert_eq!(owns[3].cardinality, Cardinality::MANY);
    assert_eq!(
        owns[2].constraints,
        &[ValueConstraint::Range {
            from: Some("0"),
            to: None,
        }]
    );
}

#[test]
fn a_relation_shares_a_derived_attribute_type() {
    assert_eq!(Employment::ATTRIBUTES.len(), 4);
    assert_eq!(Employment::ATTRIBUTES[1], Contract::TYPE);
    assert_eq!(Employment::ATTRIBUTES[0].label, "employment-since");
    assert_eq!(Employment::ATTRIBUTES[0].value, ValueType::Integer);
}

#[test]
fn a_relation_is_identified_by_its_players_unless_a_field_is_its_id() {
    assert_eq!(Employment::KEY, None);
    assert!(Employment::TYPE.owns.iter().all(|owns| !owns.key));
    assert_eq!(Marriage::KEY, Some("wedlock-id"));
    assert!(Marriage::TYPE.owns[0].key);
}

#[test]
fn a_unique_field_of_a_relation_is_unique_and_no_key() {
    let licence = Marriage::TYPE.owns[1];
    assert!(licence.unique);
    assert!(!licence.key);
}

#[test]
fn a_relation_is_written_as_its_define_statement() {
    assert_eq!(
        Employment::TYPE.to_string(),
        "relation employment, relates employee @card(1..1), relates hirer @card(1..1), \
         relates witnesses @card(0..), relates referee @card(0..1), \
         owns employment-since @card(1..1), owns contract @card(1..1), \
         owns wage @card(0..1) @range(0..), owns employment-notes @card(0..);"
    );
    assert_eq!(
        Marriage::TYPE.to_string(),
        "relation wedlock, relates spouses @card(0..), owns wedlock-id @key, \
         owns wedlock-licence @unique @card(1..1);"
    );
}

#[test]
fn an_entity_plays_the_roles_it_declares_in_the_order_declared() {
    assert_eq!(
        Person::TYPE.plays,
        [
            Plays {
                relation: "employment",
                role: "employee",
            },
            Plays {
                relation: "employment",
                role: "witnesses",
            },
            Plays {
                relation: "wedlock",
                role: "spouses",
            },
            Plays {
                relation: "employment",
                role: "referee",
            },
        ]
    );
}

#[test]
fn an_entity_plays_a_role_under_the_name_the_relation_gives_it() {
    assert_eq!(
        Company::TYPE.plays,
        [Plays {
            relation: "employment",
            role: "hirer",
        }]
    );
}

#[test]
fn a_playing_entity_is_written_with_its_roles_after_what_it_owns() {
    assert_eq!(
        Person::TYPE.to_string(),
        "entity person, owns person-id @key, owns person-name @card(1..1), \
         plays employment:employee, plays employment:witnesses, plays wedlock:spouses, \
         plays employment:referee;"
    );
    assert_eq!(
        Company::TYPE.to_string(),
        "entity organisation, owns company-id @key, plays employment:hirer;"
    );
}

#[test]
fn what_the_derives_declare_is_one_valid_define() {
    let attributes: BTreeSet<String> = Person::ATTRIBUTES
        .iter()
        .chain(Company::ATTRIBUTES)
        .chain(Employment::ATTRIBUTES)
        .chain(Marriage::ATTRIBUTES)
        .map(ToString::to_string)
        .collect();
    let types = [
        Person::TYPE.to_string(),
        Company::TYPE.to_string(),
        Employment::TYPE.to_string(),
        Marriage::TYPE.to_string(),
    ];
    let query = format!(
        "define\n{}\n{}",
        attributes.into_iter().collect::<Vec<_>>().join("\n"),
        types.join("\n")
    );
    if let Err(refusal) = typeql::parse_query(&query) {
        panic!("TypeQL refused:\n{query}\n{refusal}");
    }
}

#[test]
fn a_relation_hands_out_the_id_of_every_player_under_its_role() {
    assert_eq!(
        players_of(&employment()),
        [
            ("employee".to_owned(), id(1)),
            ("hirer".to_owned(), Value::String("acme".to_owned())),
            ("witnesses".to_owned(), id(2)),
            ("witnesses".to_owned(), id(3)),
        ],
        "an absent `referee` has no player, and each witness is one"
    );
}

#[test]
fn a_relation_hands_out_every_value_it_owns_under_its_label() {
    assert_eq!(
        owned_by(&employment()),
        [
            ("employment-since".to_owned(), Value::Integer(1843)),
            ("contract".to_owned(), Value::String("full-time".to_owned())),
            ("wage".to_owned(), Value::Integer(100)),
            (
                "employment-notes".to_owned(),
                Value::String("engines".to_owned())
            ),
        ]
    );
}

#[test]
fn a_relation_is_read_back_from_its_players_and_what_it_owns() {
    let mut players = players_of(&employment());
    players.reverse();
    let mut owned = owned_by(&employment());
    owned.reverse();
    let read = Employment::from_parts(&mut RolePlayers::new(players), &mut OwnedValues::new(owned));
    assert_eq!(read, Ok(employment()));
}

#[test]
fn a_relation_with_an_id_is_read_back_with_it() {
    let marriage = Marriage {
        id: Uuid::from_u128(9),
        spouses: BTreeSet::from([Uuid::from_u128(1), Uuid::from_u128(4)]),
        licence: "L-1".to_owned(),
    };
    assert_eq!(owned_by(&marriage)[0], ("wedlock-id".to_owned(), id(9)));
    let read = Marriage::from_parts(
        &mut RolePlayers::new(players_of(&marriage)),
        &mut OwnedValues::new(owned_by(&marriage)),
    );
    assert_eq!(read, Ok(marriage));
}

#[test]
fn a_relation_missing_a_required_player_is_refused() {
    let mut players = players_of(&employment());
    players.retain(|(role, _)| role != "hirer");
    let mut owned = OwnedValues::new(owned_by(&employment()));
    assert_eq!(
        Employment::from_parts(&mut RolePlayers::new(players), &mut owned),
        Err(DecodeRefusal::NoPlayer { role: "hirer" })
    );
}

#[test]
fn a_relation_with_two_players_in_a_single_role_is_refused() {
    let mut players = players_of(&employment());
    players.push(("referee".to_owned(), id(5)));
    players.push(("referee".to_owned(), id(6)));
    let mut owned = OwnedValues::new(owned_by(&employment()));
    assert_eq!(
        Employment::from_parts(&mut RolePlayers::new(players), &mut owned),
        Err(DecodeRefusal::TooManyPlayers {
            role: "referee",
            found: 2
        })
    );
}

#[test]
fn a_relation_whose_players_id_is_of_another_type_is_refused() {
    let mut players = players_of(&employment());
    players[0].1 = Value::Integer(1);
    let mut owned = OwnedValues::new(owned_by(&employment()));
    assert_eq!(
        Employment::from_parts(&mut RolePlayers::new(players), &mut owned),
        Err(DecodeRefusal::PlayerId {
            role: "employee",
            refusal: ValueRefusal::Mismatch {
                expected: ValueType::String,
                found: ValueType::Integer
            }
        })
    );
}

#[test]
fn a_relation_missing_a_required_value_is_refused() {
    let mut players = RolePlayers::new(players_of(&employment()));
    let mut owned = owned_by(&employment());
    owned.retain(|(label, _)| label != "contract");
    assert_eq!(
        Employment::from_parts(&mut players, &mut OwnedValues::new(owned)),
        Err(DecodeRefusal::Missing {
            attribute: "contract"
        })
    );
}

#[test]
fn the_playing_entities_are_models_like_any_other() {
    let person = Person {
        id: Uuid::from_u128(1),
        name: "Ada".to_owned(),
    };
    let company = Company {
        id: CompanyId("acme".to_owned()),
    };
    assert_eq!(person.id(), &Uuid::from_u128(1));
    assert_eq!(company.id(), &CompanyId("acme".to_owned()));
    // Every field is read, so none is dead code.
    assert_eq!(person.name, "Ada");
}
