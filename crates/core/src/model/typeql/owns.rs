//! [`Owns`]: one attribute type an entity or relation type owns.

use core::fmt;

use super::{Cardinality, ValueConstraint};

/// An ownership: the owner type may have attributes of type `attribute`.
///
/// Its [`Display`](fmt::Display) is the `owns` clause of the owner's `define` statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Owns {
    /// The label of the owned attribute type.
    pub attribute: &'static str,
    /// How many of it one owner may have. A [`key`](Self::key) is always exactly one.
    pub cardinality: Cardinality,
    /// Whether it identifies its owner (`@key`): unique and exactly one.
    pub key: bool,
    /// Whether no two owners may share a value (`@unique`), across the owner's subtypes too.
    pub unique: bool,
    /// The limits on the values owned here, beside those of the attribute type itself.
    pub constraints: &'static [ValueConstraint],
}

impl fmt::Display for Owns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "owns {}", self.attribute)?;
        if self.key {
            // `@key` is `@unique` and `@card(1..1)` and may be combined with neither.
            f.write_str(" @key")?;
        } else {
            if self.unique {
                f.write_str(" @unique")?;
            }
            write!(f, " {}", self.cardinality)?;
        }
        for constraint in self.constraints {
            write!(f, " {constraint}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owns(attribute: &'static str) -> Owns {
        Owns {
            attribute,
            cardinality: Cardinality::ONE,
            key: false,
            unique: false,
            constraints: &[],
        }
    }

    #[test]
    fn a_key_is_written_alone() {
        let id = Owns {
            key: true,
            unique: true,
            ..owns("person-id")
        };
        assert_eq!(id.to_string(), "owns person-id @key");
    }

    #[test]
    fn a_unique_ownership_keeps_its_cardinality() {
        let email = Owns {
            unique: true,
            cardinality: Cardinality::OPTIONAL,
            ..owns("email")
        };
        assert_eq!(email.to_string(), "owns email @unique @card(0..1)");
    }

    #[test]
    fn constraints_follow_the_cardinality() {
        let age = Owns {
            constraints: &[ValueConstraint::Range {
                from: Some("0"),
                to: Some("150"),
            }],
            ..owns("person-age")
        };
        assert_eq!(
            age.to_string(),
            "owns person-age @card(1..1) @range(0..150)"
        );
    }
}
