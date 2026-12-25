//! [`ByPlayers`]: the identity of a relation that has no key of its own.

use super::PlayerIdentity;

/// The [`Identity`](crate::model::TypeqlRelation::Identity) of a relation model with no
/// `#[relation(id)]` field: one instance is identified by all its players, so no two have
/// exactly the same.
///
/// It is a marker and is never built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByPlayers;

impl PlayerIdentity for ByPlayers {}
