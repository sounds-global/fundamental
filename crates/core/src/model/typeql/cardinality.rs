//! [`Cardinality`]: how many of something an instance may have.

use core::fmt;

/// The `@card` of an ownership or a role: at least `min`, and at most `max` when there is one.
///
/// Always written out, never left to TypeDB's defaults, so a schema reads the same whatever
/// the server's default is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cardinality {
    /// The fewest allowed.
    pub min: u64,
    /// The most allowed; `None` for no upper bound.
    pub max: Option<u64>,
}

impl Cardinality {
    /// Exactly one: a required field.
    pub const ONE: Self = Self {
        min: 1,
        max: Some(1),
    };

    /// None or one: an `Option` field.
    pub const OPTIONAL: Self = Self {
        min: 0,
        max: Some(1),
    };

    /// Any number: a set field.
    pub const MANY: Self = Self { min: 0, max: None };

    /// Whether at most one is allowed, which is what TypeQL's `update` requires.
    #[must_use]
    pub const fn is_single(self) -> bool {
        matches!(self.max, Some(0 | 1))
    }
}

impl fmt::Display for Cardinality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.max {
            Some(max) => write!(f, "@card({}..{max})", self.min),
            None => write!(f, "@card({}..)", self.min),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cardinality_is_written_with_both_bounds_or_an_open_end() {
        assert_eq!(Cardinality::ONE.to_string(), "@card(1..1)");
        assert_eq!(Cardinality::OPTIONAL.to_string(), "@card(0..1)");
        assert_eq!(Cardinality::MANY.to_string(), "@card(0..)");
    }

    #[test]
    fn only_a_bound_of_one_or_less_is_single() {
        assert!(Cardinality::ONE.is_single());
        assert!(Cardinality::OPTIONAL.is_single());
        assert!(!Cardinality::MANY.is_single());
        let two = Cardinality {
            min: 0,
            max: Some(2),
        };
        assert!(!two.is_single());
    }
}
