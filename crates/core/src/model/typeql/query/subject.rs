//! [`Subject`]: what a comparison compares.

use super::Var;

/// The left side of a comparison.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// An attribute an instance owns.
    Attribute {
        /// The instance that owns it.
        owner: Var,
        /// The label of the attribute type.
        attribute: &'static str,
    },
    /// The value a `reduce` stage computed for a group: a count, a sum, a mean.
    Reduced,
}
