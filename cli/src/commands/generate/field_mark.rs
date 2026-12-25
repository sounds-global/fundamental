//! [`FieldMark`]: what a TypeDB model's field is beside a plain attribute.

use crate::CliError;

/// The mark a `name:type@mark` field specification ends in: only a TypeDB model has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldMark {
    /// `@unique`: no two entities hold the same value (`#[entity(unique)]`).
    Unique,
    /// `@key`: the relation's own key (`#[relation(id)]`), so two may have the same players.
    Key,
}

impl FieldMark {
    /// The mark `name` names, in the field specification `spec`.
    ///
    /// # Errors
    /// [`CliError::InvalidField`] for a name that is neither `unique` nor `key`.
    pub(crate) fn parse(spec: &str, name: &str) -> Result<Self, CliError> {
        match name.trim() {
            "unique" => Ok(Self::Unique),
            "key" => Ok(Self::Key),
            other => Err(CliError::InvalidField {
                spec: spec.to_owned(),
                reason: format!("unknown mark `@{other}`; a field is marked `@unique` or `@key`"),
            }),
        }
    }

    /// The mark as a field specification spells it.
    pub(crate) const fn spelled(self) -> &'static str {
        match self {
            Self::Unique => "@unique",
            Self::Key => "@key",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mark_is_read_by_its_name_whatever_surrounds_it() {
        assert_eq!(
            FieldMark::parse("a:b@unique", " unique ").unwrap(),
            FieldMark::Unique
        );
        assert_eq!(FieldMark::parse("a:b@key", "key").unwrap(), FieldMark::Key);
    }

    #[test]
    fn a_mark_is_spelled_as_it_is_typed() {
        assert_eq!(FieldMark::Unique.spelled(), "@unique");
        assert_eq!(FieldMark::Key.spelled(), "@key");
    }
}
