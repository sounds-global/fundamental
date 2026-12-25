//! [`ObjectKind`]: whether a type that has instances with owners and players is an entity
//! or a relation type.

use std::fmt;

/// The kind of an [`ObjectModel`](super::object_model::ObjectModel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ObjectKind {
    /// An entity type.
    Entity,
    /// A relation type.
    Relation,
}

impl fmt::Display for ObjectKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Entity => "entity",
            Self::Relation => "relation",
        })
    }
}
