//! [`KeyIdentity`]: a relation identity that is a key.

use super::OwnedField;

/// The identity of a relation model that is addressed by a key: [`ByKey`](super::ByKey).
///
/// A repository's `find`, `exists` and `delete` ask for it, so calling one on a relation
/// identified by its players does not compile.
#[diagnostic::on_unimplemented(
    message = "this relation has no key to be addressed by: it is identified by its players",
    label = "a relation with no `#[relation(id)]` field",
    note = "Address it by its players, with `find_by_players` or `delete_by_players`, or list \
            the relations one entity plays in with `of_player`.",
    note = "To address it by a key, give the model a field marked `#[relation(id)]`."
)]
pub trait KeyIdentity {
    /// The type of the key: that of the model's `#[relation(id)]` field.
    type Id: OwnedField;
}
