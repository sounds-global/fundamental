//! [`OwnsModel`]: one ownership of a [`SchemaModel`](super::SchemaModel).

use fundamental_core::model::typeql::{Cardinality, Owns};

use super::constraints::Constraints;

/// An ownership, owned and comparable, without its owner and attribute labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnsModel {
    /// How many one owner may have; exactly one for a key.
    pub(crate) cardinality: Cardinality,
    /// Whether it is the owner's `@key`.
    pub(crate) key: bool,
    /// Whether it is `@unique`; a key always is.
    pub(crate) unique: bool,
    /// The constraints on the values owned here.
    pub(crate) constraints: Constraints,
}

impl OwnsModel {
    /// What TypeDB applies to an ownership declared with no `@card`.
    pub(crate) const DEFAULT_CARDINALITY: Cardinality = Cardinality::OPTIONAL;

    /// The ownership a model declares; refused by what is wrong with its constraints, as
    /// [`Constraints::of`] says it.
    pub(crate) fn of(declared: &Owns) -> Result<Self, String> {
        Ok(Self {
            key: declared.key,
            unique: declared.unique,
            cardinality: declared.cardinality,
            constraints: Constraints::of(declared.constraints)?,
        }
        .normalised())
    }

    /// The same ownership with what a key implies spelled out, so two spellings compare equal.
    pub(crate) fn normalised(mut self) -> Self {
        if self.key {
            self.unique = true;
            self.cardinality = Cardinality::ONE;
        }
        self
    }

    /// The `@key`, or the `@unique` and `@card`, as a declaration lists them after a space.
    pub(crate) fn identity_written(&self) -> String {
        if self.key {
            return " @key".to_owned();
        }
        let unique = if self.unique { " @unique" } else { "" };
        format!("{unique} {}", self.cardinality)
    }

    /// The `owns` clause for `attribute`.
    pub(crate) fn written(&self, attribute: &str) -> String {
        format!(
            "owns {attribute}{}{}",
            self.identity_written(),
            self.constraints.written()
        )
    }
}
