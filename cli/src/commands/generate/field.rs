//! A parsed model field: a `snake_case` name, a verbatim Rust type, and a TypeDB mark.

use super::FieldMark;
use crate::CliError;

/// One `name:type` field of a generated model: a `snake_case` name and a verbatim Rust type. A
/// TypeDB model's field may end in a mark, `name:type@unique` or `name:type@key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    name: String,
    rust_type: String,
    mark: Option<FieldMark>,
}

impl Field {
    /// Parse and validate a `name:type` field specification, with its `@mark` when it has one.
    ///
    /// # Errors
    /// [`CliError::InvalidField`] if it is not `name:type` with a `snake_case` name and a type,
    /// or ends in a mark that is neither `@unique` nor `@key`.
    pub(crate) fn parse(spec: &str) -> Result<Self, CliError> {
        let (name, rust_type) = spec.split_once(':').ok_or_else(|| CliError::InvalidField {
            spec: spec.to_string(),
            reason: "expected `name:type`".to_string(),
        })?;
        let name = name.trim();
        // No Rust type holds an `@`, so what follows one is the mark.
        let (rust_type, mark) = match rust_type.split_once('@') {
            Some((rust_type, mark)) => (rust_type, Some(FieldMark::parse(spec, mark)?)),
            None => (rust_type, None),
        };
        let rust_type = rust_type.trim();

        if rust_type.is_empty() {
            return Err(CliError::InvalidField {
                spec: spec.to_string(),
                reason: "the type is empty".to_string(),
            });
        }
        Self::validate_name(spec, name)?;

        Ok(Self {
            name: name.to_string(),
            rust_type: rust_type.to_string(),
            mark,
        })
    }

    /// The field's TypeDB mark, when its specification ends in one.
    pub(crate) fn mark(&self) -> Option<FieldMark> {
        self.mark
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn rust_type(&self) -> &str {
        &self.rust_type
    }

    fn validate_name(spec: &str, name: &str) -> Result<(), CliError> {
        if name.is_empty() {
            return Err(CliError::InvalidField {
                spec: spec.to_string(),
                reason: "the field name is empty".to_string(),
            });
        }
        let first = name.chars().next().expect("name is non-empty");
        if !first.is_ascii_lowercase() && first != '_' {
            return Err(CliError::InvalidField {
                spec: spec.to_string(),
                reason: "the field name must start with a lowercase letter or underscore"
                    .to_string(),
            });
        }
        if let Some(bad) = name
            .chars()
            .find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_'))
        {
            return Err(CliError::InvalidField {
                spec: spec.to_string(),
                reason: format!(
                    "invalid character '{bad}' in field name: only lowercase letters, digits, and underscores are allowed"
                ),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_whitespace_around_the_parts() {
        let f = Field::parse(" views : i64 ").unwrap();
        assert_eq!(f.name(), "views");
        assert_eq!(f.rust_type(), "i64");
    }

    #[test]
    fn a_field_without_a_mark_has_none() {
        assert_eq!(Field::parse("views:i64").unwrap().mark(), None);
    }

    #[test]
    fn a_mark_follows_the_type_and_is_not_part_of_it() {
        let unique = Field::parse("email:String@unique").unwrap();
        assert_eq!(unique.rust_type(), "String");
        assert_eq!(unique.mark(), Some(FieldMark::Unique));
        let key = Field::parse("number: Option<String> @key").unwrap();
        assert_eq!(key.rust_type(), "Option<String>");
        assert_eq!(key.mark(), Some(FieldMark::Key));
    }

    #[test]
    fn an_unknown_mark_is_rejected_naming_the_two_there_are() {
        let err = Field::parse("email:String@indexed").expect_err("no such mark");
        assert!(
            matches!(&err, CliError::InvalidField { reason, .. } if reason.contains("`@unique` or `@key`")),
            "{err:?}"
        );
    }

    #[test]
    fn a_mark_with_no_type_before_it_is_an_empty_type() {
        let err = Field::parse("email:@unique").expect_err("empty type");
        assert!(
            matches!(&err, CliError::InvalidField { reason, .. } if reason == "the type is empty"),
            "{err:?}"
        );
    }

    #[test]
    fn missing_colon_is_rejected() {
        let err = Field::parse("title").expect_err("no colon");
        assert!(matches!(err, CliError::InvalidField { .. }));
    }

    #[test]
    fn empty_type_is_rejected() {
        let err = Field::parse("title:").expect_err("empty type");
        assert!(matches!(err, CliError::InvalidField { .. }));
    }

    #[test]
    fn a_non_snake_case_name_is_rejected() {
        let err = Field::parse("Title:String").expect_err("uppercase name");
        assert!(matches!(err, CliError::InvalidField { .. }));
    }

    #[test]
    fn a_hyphen_in_the_name_is_rejected() {
        let err = Field::parse("my-field:String").expect_err("hyphen");
        assert!(matches!(err, CliError::InvalidField { .. }));
    }
}
