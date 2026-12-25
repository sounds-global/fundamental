//! [`ModelKind`]: whether a TypeDB model is an entity or a relation.

/// What a generated TypeDB model is: an entity, or a relation between entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelKind {
    /// A `#[derive(Entity)]` struct: a thing with an id and attributes.
    Entity,
    /// A `#[derive(Relation)]` struct: roles, each played by an entity, and attributes.
    Relation,
}

impl ModelKind {
    /// The `TypeqlSchema` method that registers a model of this kind, which is also the name of
    /// the attribute its fields are marked with.
    pub(crate) const fn method(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::Relation => "relation",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_names_the_schema_method_that_registers_it() {
        assert_eq!(ModelKind::Entity.method(), "entity");
        assert_eq!(ModelKind::Relation.method(), "relation");
    }
}
