//! A ciphertext is bound to the labels of its type and of its attribute, so a rename of either
//! would leave every stored secret unreadable: `was` beside an encrypted field does not compile.

use fundamental_core::secrets::SecretString;
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Treatment::patient))]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(was = "patient-illness")]
    diagnosis: SecretString,
}

#[derive(Entity)]
#[entity(was = "physician", plays(Treatment::doctor))]
struct Doctor {
    #[entity(id)]
    id: String,
    licence: Option<SecretString>,
}

#[derive(Relation)]
#[relation(was = "care")]
struct Treatment {
    #[relation(id)]
    id: String,
    #[relation(role(Patient))]
    patient: String,
    #[relation(role(Doctor))]
    doctor: String,
    notes: SecretString,
}

fn main() {}
