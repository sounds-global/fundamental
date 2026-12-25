//! The model the generated sequences store, and the people they are made of.

use std::collections::BTreeSet;

use fundamental_macros::{Attribute, Entity};
use proptest::collection::btree_set;
use proptest::option;
use proptest::prelude::{Just, Strategy, prop_oneof};
use proptest::sample::select;

/// Where a person's profile stands: one of two values, so that a third is refused.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
#[attribute(values("draft", "live"))]
pub struct Stage(pub String);

/// A model with a key, a unique value, a range, a set and optional fields.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Person {
    #[entity(id)]
    pub id: String,
    pub name: String,
    pub nickname: Option<String>,
    pub tags: BTreeSet<String>,
    #[entity(unique)]
    pub email: String,
    #[entity(range(min = 0, max = 150))]
    pub age: Option<u8>,
    pub stage: Stage,
    pub ratio: f64,
}

/// One of five ids: few enough that sequences insert a key twice and update what is stored.
pub fn id() -> impl Strategy<Value = String> {
    (0..5_u8).prop_map(|n| format!("p{n}"))
}

fn words(of: &[&str]) -> impl Strategy<Value = String> + use<> {
    select(of.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>())
}

/// A person; now and then with an age out of its range or a stage that is not allowed, and
/// often with an address somebody else may hold.
pub fn person() -> impl Strategy<Value = Person> {
    let age = prop_oneof![12 => 0..=150_u8, 1 => Just(200_u8)];
    let stage = prop_oneof![6 => Just("draft"), 6 => Just("live"), 1 => Just("retired")];
    (
        id(),
        words(&["Ada", "Bob", "Carl", "Dora", "it's \"q\"; $x\n"]),
        option::of(words(&["the countess", "bobby"])),
        btree_set(words(&["x", "notes", "engine"]), 0..3),
        (0..6_u8).prop_map(|n| format!("m{n}@example.com")),
        option::of(age),
        stage,
        select(vec![0.0, 0.25, 0.5, 1.0]),
    )
        .prop_map(
            |(id, name, nickname, tags, email, age, stage, ratio)| Person {
                id,
                name,
                nickname,
                tags,
                email,
                age,
                stage: Stage(stage.to_owned()),
                ratio,
            },
        )
}
