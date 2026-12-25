//! TypeDB holds only the ciphertext of an encrypted field, so a hand-written query does not
//! name one as `{Type::field}`, where a value to compare or to write would follow: neither a
//! field that is always set nor an optional one.

use fundamental::typeql::typeql;
use fundamental_core::secrets::SecretString;
use fundamental_macros::Entity;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    name: String,
    diagnosis: SecretString,
    insurance: Option<SecretString>,
}

fn main() {
    let text = "influenza";
    let _ = typeql! { match $p isa {Patient}, has {Patient::diagnosis} == {text}; };
    let _ = typeql! { match $p isa {Patient}, has {Patient::insurance} $i; select $i; };
}
