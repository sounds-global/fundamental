//! [`RoleModel`]: one role of a relation type of a [`SchemaModel`](super::SchemaModel).

use fundamental_core::model::typeql::{Cardinality, Role};

/// A role, owned and comparable, without its relation and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RoleModel {
    /// The supertype's role it specialises, if any.
    pub(crate) specialises: Option<String>,
    /// Whether it is `@abstract`.
    pub(crate) is_abstract: bool,
    /// How many players one relation may have in it.
    pub(crate) cardinality: Cardinality,
}

impl RoleModel {
    /// What TypeDB applies to a role declared with no `@card`.
    pub(crate) const DEFAULT_CARDINALITY: Cardinality = Cardinality::OPTIONAL;

    /// The role a model declares.
    pub(crate) fn of(declared: &Role) -> Self {
        Self {
            specialises: declared.specialises.map(str::to_owned),
            is_abstract: declared.is_abstract,
            cardinality: declared.cardinality,
        }
    }

    /// The `relates` clause for the role named `name`.
    pub(crate) fn written(&self, name: &str) -> String {
        let mut text = format!("relates {name}");
        if let Some(specialised) = &self.specialises {
            text.push_str(" as ");
            text.push_str(specialised);
        }
        if self.is_abstract {
            text.push_str(" @abstract");
        }
        format!("{text} {}", self.cardinality)
    }
}
