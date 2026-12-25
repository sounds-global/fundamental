//! `sealing` marks a `SecretString` that was a `String`, `unsealing` a `String` that was a
//! `SecretString`: a field goes one way, between text and its ciphertext, and what an
//! encrypted field refuses a field in transition refuses too.

use std::collections::BTreeSet;

use fundamental_core::secrets::{SecretBytes, SecretString};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
struct StillText {
    #[entity(id)]
    id: String,
    #[entity(sealing)]
    diagnosis: String,
}

#[derive(Entity)]
struct NeverText {
    #[entity(id)]
    id: String,
    #[entity(sealing)]
    scan: SecretBytes,
}

#[derive(Entity)]
struct StillSecret {
    #[entity(id)]
    id: String,
    #[entity(unsealing)]
    diagnosis: SecretString,
}

#[derive(Entity)]
struct StillKeyed {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii", unsealing)]
    diagnosis: String,
}

#[derive(Entity)]
struct BothWays {
    #[entity(id)]
    id: String,
    #[entity(sealing, unsealing)]
    diagnosis: SecretString,
}

#[derive(Entity)]
struct Token {
    #[entity(id, sealing)]
    value: SecretString,
}

#[derive(Entity)]
struct Account {
    #[entity(id)]
    id: String,
    #[entity(unique, unsealing)]
    tax_number: String,
}

#[derive(Entity)]
struct Card {
    #[entity(id)]
    id: String,
    #[entity(unsealing, regex = "^[0-9]{16}$")]
    number: String,
}

#[derive(Entity)]
struct Vault {
    #[entity(id)]
    id: String,
    #[entity(unsealing)]
    codes: BTreeSet<String>,
}

#[derive(Entity)]
struct Renamed {
    #[entity(id)]
    id: String,
    #[entity(was = "renamed-illness", sealing)]
    diagnosis: SecretString,
}

#[derive(Entity)]
#[entity(plays(Visit::patient))]
struct Patient {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Visit {
    #[relation(role(Patient))]
    patient: String,
}

#[derive(Relation)]
struct Treatment {
    #[relation(role(Patient))]
    patient: String,
    #[relation(unsealing)]
    notes: String,
}

fn main() {}
