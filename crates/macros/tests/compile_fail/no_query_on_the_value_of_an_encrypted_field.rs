//! TypeDB holds only the ciphertext of an encrypted field, so a query cannot compare, search,
//! sort or group by its value. Whether an optional one holds a value, it can ask.

use fundamental_core::model::typeql::query::{FieldHandle, GroupKey, Queryable, Var};
use fundamental_core::secrets::SecretString;
use fundamental_macros::Entity;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    diagnosis: SecretString,
    insurance: Option<SecretString>,
}

fn keyed<K: GroupKey>(_key: &K) {}

fn main() {
    let patient = <Patient as Queryable>::Fields::at(Var::slot(0));
    let _ = patient.diagnosis.eq("flu");
    let _ = patient.insurance.contains("INS");
    let _ = patient.diagnosis.asc();
    keyed(&patient.insurance);
    let _ = patient.insurance.is_some();
}
