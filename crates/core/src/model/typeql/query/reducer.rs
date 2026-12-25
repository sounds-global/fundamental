//! [`Reducer`]: one reduction of one field, and the type it answers.

use core::marker::PhantomData;

use super::{ReductionKind, Var};

/// A reduction of one field over the instances a query matches, read as a `V`.
///
/// Made by a field handle: `p.age.mean()`, `p.name.max()`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
#[non_exhaustive]
pub struct Reducer<V> {
    /// What is computed.
    pub kind: ReductionKind,
    /// The instance that owns the reduced attribute.
    pub owner: Var,
    /// The label of the attribute type.
    pub attribute: &'static str,
    /// Whether an instance may own none, and is then counted in its group all the same.
    pub optional: bool,
    /// `fn() -> V`, so the answer's type cannot change the reducer's auto traits.
    answer: PhantomData<fn() -> V>,
}

impl<V> Reducer<V> {
    /// The reduction `kind` of the `attribute` that `owner` owns.
    pub const fn new(
        kind: ReductionKind,
        owner: Var,
        attribute: &'static str,
        optional: bool,
    ) -> Self {
        Self {
            kind,
            owner,
            attribute,
            optional,
            answer: PhantomData,
        }
    }
}
