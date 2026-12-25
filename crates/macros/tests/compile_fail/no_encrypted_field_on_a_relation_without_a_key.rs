//! A ciphertext is bound to the key of its instance, and a relation identified by its players
//! has none: neither one that declares no `#[relation(id)]`, nor a subtype of one.

use fundamental_core::secrets::SecretString;
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Visit::patient))]
struct Patient {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Treatment {
    #[relation(role(Patient))]
    patient: String,
    notes: SecretString,
}

#[derive(Relation)]
struct Visit {
    #[relation(role(Patient))]
    patient: String,
}

#[derive(Relation)]
struct Admission {
    #[relation(sub)]
    visit: Visit,
    reason: Option<SecretString>,
}

fn main() {}
