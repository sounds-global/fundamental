//! [`Hop`]: one step of a traversal, between a player and a relation.

/// One step from an instance to another it is linked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hop {
    /// From a player to a relation it plays a role in.
    Relation {
        /// The label of the relation type.
        relation: &'static str,
        /// The name of the role the player has in it.
        role: &'static str,
    },
    /// From a relation to a player of one of its roles.
    Player {
        /// The name of the role.
        role: &'static str,
    },
}
