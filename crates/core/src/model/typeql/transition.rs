//! [`Transition`]: which way a stored field is being converted in place.

use core::fmt;

use super::{SealedField, ValueConstraint};

/// Which way a field is being converted where it is stored, between plain text and
/// ciphertext, while the values under its attribute type are some of each.
///
/// ```
/// use fundamental_core::model::typeql::{SealedField, Transition};
///
/// assert_eq!(Transition::Sealing.marker(), SealedField::SEALING);
/// assert_eq!(Transition::Unsealing.to_string(), "unsealing");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transition {
    /// Plain text is becoming ciphertext (`sealing`): a write seals, and a read opens an
    /// envelope and takes anything else as the value.
    Sealing,
    /// Ciphertext is becoming plain text (`unsealing`): a write stores the value as it is, and
    /// a read opens an envelope and takes anything else as the value.
    Unsealing,
}

impl Transition {
    /// The constraint the field's attribute type carries meanwhile, which is how a schema
    /// records the transition.
    #[must_use]
    pub const fn marker(self) -> ValueConstraint {
        match self {
            Self::Sealing => SealedField::SEALING,
            Self::Unsealing => SealedField::UNSEALING,
        }
    }
}

impl fmt::Display for Transition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sealing => "sealing",
            Self::Unsealing => "unsealing",
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn each_way_has_its_own_marker_and_its_attribute_as_its_name() {
        assert_eq!(Transition::Sealing.marker(), SealedField::SEALING);
        assert_eq!(Transition::Unsealing.marker(), SealedField::UNSEALING);
        assert_eq!(Transition::Sealing.to_string(), "sealing");
    }
}
