//! [`SortKey`]: one field a query's answers are ordered by.

use super::Var;

/// A field to sort by, and the direction.
///
/// Made by a field handle: `p.name.asc()`, `p.age.desc()`. TypeDB's sort is stable, compares
/// strings byte for byte, and puts an instance that owns no value first when ascending.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
#[non_exhaustive]
pub struct SortKey {
    /// The instance that owns the attribute.
    pub owner: Var,
    /// The label of the attribute type.
    pub attribute: &'static str,
    /// Whether the greatest comes first.
    pub descending: bool,
    /// Whether an instance may own none, and is then kept all the same.
    pub optional: bool,
}

impl SortKey {
    /// A key on the `attribute` that `owner` owns.
    pub const fn new(
        owner: Var,
        attribute: &'static str,
        descending: bool,
        optional: bool,
    ) -> Self {
        Self {
            owner,
            attribute,
            descending,
            optional,
        }
    }
}
