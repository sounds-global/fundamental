//! [`DecodeRefusal`]: why what TypeDB returned for an instance is not the model.

use core::fmt;

use super::ValueRefusal;

/// Why the attributes read for one instance cannot become its model.
///
/// The schema's constraints make each of these impossible for data written through the model;
/// one means the stored schema and the model have drifted apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DecodeRefusal {
    /// A required field's attribute is not owned.
    Missing {
        /// The attribute type's label.
        attribute: &'static str,
    },
    /// A field that holds one value owns several.
    TooMany {
        /// The attribute type's label.
        attribute: &'static str,
        /// How many values are owned.
        found: usize,
    },
    /// An owned value is not what the field holds.
    Value {
        /// The attribute type's label.
        attribute: &'static str,
        /// Why the value was refused.
        refusal: ValueRefusal,
    },
}

impl fmt::Display for DecodeRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { attribute } => {
                write!(f, "no `{attribute}` is owned, and one is required")
            }
            Self::TooMany { attribute, found } => {
                write!(
                    f,
                    "{found} values of `{attribute}` are owned, and the field holds one"
                )
            }
            Self::Value { attribute, refusal } => write!(f, "`{attribute}`: {refusal}"),
        }
    }
}

impl core::error::Error for DecodeRefusal {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Value { refusal, .. } => Some(refusal),
            Self::Missing { .. } | Self::TooMany { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use alloc::string::ToString;

    #[test]
    fn a_refusal_names_the_attribute() {
        let missing = DecodeRefusal::Missing {
            attribute: "person-name",
        };
        assert_eq!(
            missing.to_string(),
            "no `person-name` is owned, and one is required"
        );
        let many = DecodeRefusal::TooMany {
            attribute: "person-name",
            found: 2,
        };
        assert_eq!(
            many.to_string(),
            "2 values of `person-name` are owned, and the field holds one"
        );
    }
}
