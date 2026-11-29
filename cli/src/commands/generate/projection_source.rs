//! [`ProjectionSource`]: a source model of a generated projection, by its path in the domain crate.

use crate::CliError;

/// A model whose changes recompute a projection, named by its path in the domain crate, so the
/// generated `sources(..)` names it the same way from any module: `crate::slices::MineRow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectionSource {
    path: String,
}

impl ProjectionSource {
    /// The source `value` names: a path in the domain crate such as `slices::MineRow`, or a type
    /// the crate root re-exports such as `Message`. A leading `crate::` is taken as written.
    ///
    /// # Errors
    /// [`CliError::InvalidProjectionSource`] for an empty value or a segment that is no Rust
    /// identifier.
    pub(crate) fn parse(value: &str) -> Result<Self, CliError> {
        let trimmed = value.trim();
        let path = trimmed.strip_prefix("crate::").unwrap_or(trimmed);
        if path.is_empty() {
            return Err(invalid(value, "it names no model"));
        }
        if let Some(segment) = path.split("::").find(|segment| !is_identifier(segment)) {
            let reason = if segment.is_empty() {
                "it has an empty segment".to_owned()
            } else {
                format!("`{segment}` is not a Rust identifier")
            };
            return Err(invalid(value, &reason));
        }
        Ok(Self {
            path: format!("crate::{path}"),
        })
    }

    /// The path the generated file names the model by: `crate::slices::MineRow`.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }
}

/// The refusal of `value` for `reason`.
fn invalid(value: &str, reason: &str) -> CliError {
    CliError::InvalidProjectionSource {
        value: value.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Whether `segment` is an ASCII Rust identifier: a letter or `_`, then letters, digits and `_`,
/// and not `_` alone.
fn is_identifier(segment: &str) -> bool {
    let mut chars = segment.chars();
    segment != "_"
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    fn reason_for(value: &str) -> String {
        match ProjectionSource::parse(value) {
            Err(CliError::InvalidProjectionSource {
                value: named,
                reason,
            }) => {
                assert_eq!(named, value);
                reason
            }
            other => panic!("expected InvalidProjectionSource: {other:?}"),
        }
    }

    #[test]
    fn a_module_path_is_named_from_the_crate_root() {
        let source = ProjectionSource::parse("slices::MineRow").unwrap();
        assert_eq!(source.path(), "crate::slices::MineRow");
    }

    #[test]
    fn a_bare_type_is_named_as_the_crate_root_re_exports_it() {
        let source = ProjectionSource::parse("Message").unwrap();
        assert_eq!(source.path(), "crate::Message");
    }

    #[test]
    fn a_leading_crate_is_not_doubled() {
        let source = ProjectionSource::parse(" crate::models::message::Message ").unwrap();
        assert_eq!(source.path(), "crate::models::message::Message");
    }

    #[test]
    fn an_empty_source_is_refused() {
        assert_eq!(reason_for(""), "it names no model");
    }

    #[test]
    fn a_source_with_an_empty_segment_is_refused() {
        assert_eq!(reason_for("slices::::MineRow"), "it has an empty segment");
    }

    #[test]
    fn a_source_that_is_no_path_is_refused_naming_the_segment() {
        assert_eq!(
            reason_for("slices::Mine-Row"),
            "`Mine-Row` is not a Rust identifier"
        );
    }

    #[test]
    fn the_refusal_carries_its_code_and_status() {
        let error = ProjectionSource::parse("9lives").expect_err("starts with a digit");
        assert_eq!(error.error_code(), "CLI_095");
        assert_eq!(error.http_status_code(), 400);
    }
}
