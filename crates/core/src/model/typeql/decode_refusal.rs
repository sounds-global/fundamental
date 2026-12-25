//! [`DecodeRefusal`]: why what TypeDB returned for an instance is not the model.

use core::fmt;

use super::ValueRefusal;

/// Why the attributes, and for a relation the players, read for one instance cannot become its
/// model.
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
    /// A relation's required role has no player.
    NoPlayer {
        /// The role's name.
        role: &'static str,
    },
    /// A role that takes one player has several.
    TooManyPlayers {
        /// The role's name.
        role: &'static str,
        /// How many players are in the role.
        found: usize,
    },
    /// A player's id is not what the role's field holds.
    PlayerId {
        /// The role's name.
        role: &'static str,
        /// Why the id was refused.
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
            Self::NoPlayer { role } => {
                write!(f, "nobody plays `{role}`, and one player is required")
            }
            Self::TooManyPlayers { role, found } => {
                write!(
                    f,
                    "{found} players are in `{role}`, and the field holds one"
                )
            }
            Self::PlayerId { role, refusal } => {
                write!(f, "the id of a player of `{role}`: {refusal}")
            }
        }
    }
}

impl core::error::Error for DecodeRefusal {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Value { refusal, .. } | Self::PlayerId { refusal, .. } => Some(refusal),
            Self::Missing { .. }
            | Self::TooMany { .. }
            | Self::NoPlayer { .. }
            | Self::TooManyPlayers { .. } => None,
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

    #[test]
    fn a_refusal_names_the_role() {
        let nobody = DecodeRefusal::NoPlayer { role: "employee" };
        assert_eq!(
            nobody.to_string(),
            "nobody plays `employee`, and one player is required"
        );
        let many = DecodeRefusal::TooManyPlayers {
            role: "employee",
            found: 3,
        };
        assert_eq!(
            many.to_string(),
            "3 players are in `employee`, and the field holds one"
        );
    }

    #[test]
    fn a_refused_player_id_keeps_why_as_its_source() {
        use core::error::Error as _;

        let refusal = ValueRefusal::Mismatch {
            expected: crate::model::typeql::ValueType::String,
            found: crate::model::typeql::ValueType::Integer,
        };
        let id = DecodeRefusal::PlayerId {
            role: "employee",
            refusal,
        };
        assert!(
            id.to_string()
                .starts_with("the id of a player of `employee`: ")
        );
        assert!(id.source().is_some());
        assert!(
            DecodeRefusal::NoPlayer { role: "employee" }
                .source()
                .is_none()
        );
    }
}
