//! TypeDB holds only the ciphertext of an encrypted field, so nothing it would check against
//! the value can be declared on one: a key, uniqueness, a constraint, or a set.

use std::collections::BTreeSet;

use fundamental_core::secrets::{SecretJson, SecretString};
use fundamental_macros::Entity;

#[derive(Entity)]
struct Token {
    #[entity(id)]
    value: SecretString,
}

#[derive(Entity)]
struct Account {
    #[entity(id)]
    id: String,
    #[entity(unique)]
    tax_number: SecretString,
}

#[derive(Entity)]
struct Card {
    #[entity(id)]
    id: String,
    #[entity(regex = "^[0-9]{16}$")]
    number: SecretString,
}

#[derive(Entity)]
struct Vault {
    #[entity(id)]
    id: String,
    codes: BTreeSet<SecretString>,
}

#[derive(Entity)]
struct Profile {
    #[entity(id)]
    id: String,
    preferences: SecretJson<Vec<String>>,
}

fn main() {}
