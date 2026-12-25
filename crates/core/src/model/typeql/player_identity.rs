//! [`PlayerIdentity`]: a relation identity that is the relation's players.

/// The identity of a relation model that is identified by all its players:
/// [`ByPlayers`](super::ByPlayers).
///
/// A repository's `find_by_players` and `delete_by_players` ask for it, so calling one on a
/// relation with a key, of which several may have the same players, does not compile.
#[diagnostic::on_unimplemented(
    message = "this relation is addressed by its key: its players identify no single one",
    label = "a relation with a `#[relation(id)]` field",
    note = "Several relations with a key may have exactly the same players. Address one by its \
            key, with `find` or `delete`, or list those one entity plays in with `of_player`."
)]
pub trait PlayerIdentity {}
